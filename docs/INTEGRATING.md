# Integrating amba-office

This guide shows how to use the crate in your own program. Everything here uses only the
public API, the same API the AMBA desktop app uses.

![amba-office architecture](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/architecture.svg)

**Contents:** [Add the crate](#add-the-crate) · [Runnable examples](#runnable-examples) ·
[The model](#the-model-edit-gate-save) · [Recipes](#recipes) · [Errors](#errors) · [Limits](#limits) ·
[Architecture](#architecture) · [Preview in a file browser](#preview-in-a-file-browser) ·
[Viewer: pages](#viewer-drawing-pages-yourself) · [Viewer: a workbook grid](#viewer-a-workbook-grid) ·
[Host patterns](#host-patterns) · [Fonts](#fonts) · [Size](#size) · [Moving to 0.14](#moving-to-014) · [Moving to 0.13](#moving-to-013) · [Moving to 0.12](#moving-to-012) · [Moving to 0.11](#moving-to-011) · [Features](#features) · [Stability](#stability)

## Add the crate

```toml
[dependencies]
amba-office = "0.13"
serde_json = "1" # op batches are JSON values
```

## Runnable examples

Each example is short, needs no input file (except the legacy one) and prints what it did.
Run them from the crate directory:

| Example | What it shows | Run |
|---|---|---|
| [`edit_xlsx.rs`](../examples/edit_xlsx.rs) | Open or create a workbook, set cells and a formula, run the gate, save, read the value back | `cargo run --example edit_xlsx -- [IN.xlsx] [OUT.xlsx]` |
| [`docx_tracked_edit.rs`](../examples/docx_tracked_edit.rs) | Insert a paragraph as a tracked change, check it with the gate, save | `cargo run --example docx_tracked_edit -- [IN.docx] [OUT.docx] [AUTHOR]` |
| [`to_pdf.rs`](../examples/to_pdf.rs) | Render a `.docx` or `.pptx` to PDF with the bundled fonts | `cargo run --example to_pdf -- [IN.docx\|IN.pptx] [OUT.pdf]` |
| [`legacy_roundtrip.rs`](../examples/legacy_roundtrip.rs) | Edit an `.xls` or `.doc` and save it back in the same binary format | `cargo run --example legacy_roundtrip -- IN.xls\|IN.doc [OUT]` |
| [`preview`](../examples/preview/main.rs) | Thumbnail, page count and PDF of a file with timings; `--bench` ([BENCH.md](../BENCH.md)) | `cargo run --example preview -- FILE` |

The test `tests/examples_run.rs` runs the first four on every CI run, so they stay correct.

Run one with `cargo run --example edit_xlsx`.

## The model: edit, gate, save

![One cell edit, end to end](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/edit-flow.svg)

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

### The core idea: edit → gate → save

```mermaid
sequenceDiagram
    autonumber
    participant App as Your app
    participant Eng as Engine (xlsx/docx/pptx)
    participant Gate as Gate
    App->>Eng: original bytes + JSON op batch
    Note over Eng: parse only the parts the ops touch,<br/>copy every other zip entry raw
    Eng-->>App: new bytes + scope (what it declared)
    App->>Gate: original, new bytes, scope
    Note over Gate: opens? well-formed? consistent?<br/>any change outside the scope?
    alt report.ok
        Gate-->>App: ✅ write the file
    else problems
        Gate-->>App: ❌ reject, original untouched
    end
```

| | Rule |
|---|---|
| 🧱 | **Untouched parts stay byte-identical**: charts, pivots, custom XML, extensions |
| 📋 | **Every change is declared** in a scope; the gate rejects anything else |
| ✍️ | **Tracked changes** in docx: "accept all" must equal the untracked edit |
| 🧯 | **Hostile files are errors, not crashes**: size limits on every zip and compound file |

## Recipes

Short snippets for common jobs (moved here from the README).

### Edit cells and verify

```rust,no_run
use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::ops::parse_ops;
use serde_json::json;

fn main() -> Result<(), String> {
    let input = std::fs::read("book.xlsx").map_err(|e| e.to_string())?;
    let ops = parse_ops(&json!([
        { "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "B2", "value": 12 },
            { "ref": "D10", "formula": "=SUM(D2:D5)" }
        ] }
    ]))?;

    // Apply in memory; cached formula values are recalculated.
    let edited = edit_xlsx_bytes(&input, &ops)?;

    // Reject anything outside the declared scope before writing.
    let report = verify_xlsx_edit(&input, &edited.bytes, &edited.scope);
    if !report.ok {
        return Err(report.problems.join("\n"));
    }
    println!("{} of {} parts byte-identical", report.parts_identical, report.parts_total);
    std::fs::write("book.xlsx", &edited.bytes).map_err(|e| e.to_string())
}
```

### Show and save today's values of `TODAY()`

A file holds the values of the day it was saved. Say what time it is, and `TODAY()`, `NOW()` and every
formula that depends on them have the values of that moment. The crate reads neither the clock nor the time
zone for a formula: without a clock these cells keep what the file has.

```rust,no_run
use amba_office::clock::LocalTime;
use amba_office::edit::edit_at;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::view::ViewWorkbook;

fn main() -> Result<(), String> {
    // From your clock, in the person's time zone.
    let now = LocalTime::new(2026, 3, 15, 9, 30, 0);
    let input = std::fs::read("invoices.xlsx").map_err(|e| e.to_string())?;

    // Shows today's values. The file is not changed.
    let book = ViewWorkbook::from_bytes(input.clone())?.with_clock(now);
    println!("{:?}", book.sheet_at(0)?.cell(0, 1).map(|c| c.value));

    // An edit saves the values of its moment, together with the change. Take the time once per edit.
    let ops = parse_ops(&serde_json::json!([
        { "op": "set_cells", "sheet": "Sheet1", "cells": [{ "ref": "A1", "value": 5 }] }
    ]))?;
    let edited = edit_at(&input, &ops, false, now, |_| Ok(()))?;
    let _next = ViewWorkbook::from_bytes(edited.bytes)?.with_clock(now);
    Ok(())
}
```

A cell whose new value is not certain keeps the saved one, and `ViewSheet::is_outdated` says so. With
`amba-office-session`, `Ports::with_clock` does all of this.

### Workbooks that are calculated by hand

A workbook can be set to manual calculation (Formulas → Calculation Options → Manual in Excel). An edit then calculates
only the formulas it writes and those without a value, and every other formula keeps the value it has. The result says so
(`RecalcStats::values_wait`), and so do the file (`calcCompleted="0"`) and a view of it (`ViewWorkbook::values_wait`).
`Op::Calculate` calculates the whole workbook, as F9 does:

```rust
# fn f(bytes: Vec<u8>) -> Result<(), String> {
use amba_office::edit::edit_xlsx_bytes;
use amba_office::xlsx::{ops::Op, view::ViewWorkbook};

if ViewWorkbook::from_bytes(bytes.clone())?.values_wait() {
    let done = edit_xlsx_bytes(&bytes, &[Op::Calculate {}])?;
    assert!(!done.recalc.values_wait);
}
# Ok(()) }
```

Look at it before you use values for something else: a total of such a workbook may be an old one. Excel calculates such
a workbook when it saves it, unless that is switched off; here each edit is a save, so that is left to the person.

### Format a number the way Excel shows it

```rust
use amba_office::numfmt::{format, FormatOptions, Locale, Value};

let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
assert_eq!(format(Value::Number(1234.5), "#,##0.00", &vi).text, "1.234,50");
assert_eq!(format(Value::Number(46000.0), "dd/mm/yyyy", &vi).text, "09/12/2025");
```

The signs of numbers and dates are data beside the language, for a person whose region is not that of
the page:

```rust
use amba_office::numfmt::{format, FormatOptions, Locale, NumberLocale, Value};

let locale = Locale::EnUs.with_numbers(NumberLocale::VI_VN);
let opts = FormatOptions { locale, ..Default::default() };
assert_eq!(format(Value::Number(1234.5), "#,##0.00", &opts).text, "1.234,50");
```

A page gives the editors the same as `{ language, numbers }`, and its host passes on what they send:
the locale as it is, and `numbers` of each written or pasted cell. A paste that the host writes as edits
has `CellEdit::pasted`. Take the user's own setting first,
then the region of the computer, then US English. JSON of a program, format codes and formulas keep `.`.

<details>
<summary><b>Read a window of a sheet with its styles</b></summary>

```rust,no_run
use amba_office::numfmt::Locale;
use amba_office::xlsx::paint::paint_cell;
use amba_office::xlsx::view::ViewWorkbook;

fn main() -> Result<(), String> {
    let book = ViewWorkbook::open("report.xlsx")?;
    let sheet = book.sheet_at(0)?; // parsed lazily, then cached
    let styles = book.style_table(Locale::ViVn)?;

    let tile = sheet.tile(0..50, 0..10); // rows 0..50, columns 0..10, 0-based
    for cell in &tile.cells {
        let painted = paint_cell(&styles, &sheet, cell);
        if let Some(f) = &painted.formatted {
            println!("({}, {}) {:?} bold={}", cell.row, cell.col, f.text, painted.style.font.bold);
        }
    }
    Ok(())
}
```

</details>

<details>
<summary><b>Encode a tile for a canvas viewer</b></summary>

```rust,no_run
use amba_office::numfmt::Locale;
use amba_office::xlsx::tile_codec::{decode_tile, encode_tile};
use amba_office::xlsx::view::ViewWorkbook;

fn main() -> Result<(), String> {
    let book = ViewWorkbook::open("report.xlsx")?;
    let sheet = book.sheet_at(0)?;
    let styles = book.style_table(Locale::EnUs)?;

    let bytes = encode_tile(&sheet, &styles, 0, 0..200, 0..30);
    let tile = decode_tile(&bytes)?; // viewers decode the same bytes in JavaScript
    println!("{} cells, {} styles, {} bytes", tile.cells.len(), tile.styles.len(), bytes.len());
    Ok(())
}
```

</details>

<details>
<summary><b>Lower the zip limits for untrusted input</b></summary>

```rust,no_run
use amba_office::docx::Document;
use amba_office::zip_limits::Limits;

let limits = Limits::default()
    .with_max_part_bytes(32 << 20)
    .with_max_total_bytes(128 << 20);
let doc = Document::open_with_limits(std::fs::read("in.docx").unwrap(), &limits);
```

</details>

### Preview a file (thumbnail, PDF)

```rust,no_run
use amba_office::preview::{Document, Limits};

let bytes = std::fs::read("deck.pptx").unwrap();
let limits = Limits::default().with_timeout(std::time::Duration::from_secs(2));
let mut doc = Document::open(&bytes, Some("deck.pptx"), &limits).unwrap();
let thumb = doc.thumbnail(256).unwrap(); // RGBA, long side <= 256, Embedded or Rendered
let pdf = doc.to_pdf(Some(0..10)).unwrap(); // feature `pdf`
```

Bytes in, pixels out: no paths, threads or panics; see
[Preview in a file browser](#preview-in-a-file-browser).

These snippets were the README's doc tests (the number-format one also ran); the README's quick start is still compiled as one.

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

| Check (every zip package) | Default |
|---|---|
| Entries | 10,000 |
| One entry, uncompressed | 256 MB |
| Whole package, uncompressed | 1 GB |
| Compression ratio, entries over 1 MB | 200 : 1 |

Sizes are counted while inflating, so a header that understates a size does not help. Over a
limit, the error starts with `package_too_large`. `open_with_limits` and
`from_bytes_with_limits` take your own limits.

## Architecture

```mermaid
flowchart TB
    subgraph L4[Entry points]
        ED[edit · edit_docx · edit_pptx]
        GT[gate · gate_docx · gate_pptx · gate_bin]
        VW[xlsx::view · tile_codec]
        LY[docx_layout · pptx_layout<br/>xlsx::print · markdown]
    end
    subgraph L3[Format engines]
        XE[xlsx::Workbook<br/>+ recalc]
        DE[docx::Document]
        PE[pptx::Deck]
    end
    subgraph L2[Shared building blocks]
        ST[style_table · numfmt · color]
        TX[text engine]
        DL[display list<br/>PNG · AMBD · PDF]
    end
    subgraph L1[Containers]
        OPC[opc::Parts<br/>zip, raw copy]
        BR[xls · doc · ppt · xlsb · ods<br/>bridges]
        CFB[cfb<br/>compound files]
    end

    ED --> XE & DE & PE
    GT --> XE & DE & PE
    VW --> ST
    LY --> ST & TX
    TX --> DL
    XE & DE & PE --> OPC
    BR --> CFB
    BR -. in-memory OOXML .-> OPC
```

Legacy binary files are bridged into an in-memory OOXML package, go through the same engines
and gates, and are written back in their own format. Module-by-module design, invariants and
where tests live: [ARCHITECTURE.md](../ARCHITECTURE.md).

## Preview in a file browser

<!-- shot: pdf-page -->
![A page rendered to PDF](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/pdf-page.png)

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
- Errors: `Encrypted`, `WrongPassword`, `UnsupportedEncryption(why)`, `Unsupported(format)`,
  `Corrupt(why)`, `TooLarge(which_limit)`, `Timeout`, `OutOfRange`, `Cancelled`.

### Files with a password

`Document::open` tries no password and answers `Encrypted`. Ask for one and call
`Document::open_with_password`, which takes `.docx`, `.xlsx` and `.pptx` (feature `encryption`) and
`.doc`, `.xls` and `.ppt` (feature `legacy`):

```rust,no_run
use amba_office::preview::{bundled_fonts, Cancel, Document, Error, Limits};

/// `None`: ask again.
fn open(bytes: &[u8], password: &str, cancel: &Cancel) -> Result<Option<Document>, Error> {
    let limits = Limits::page().with_cancel(cancel);
    match Document::open_with_password(bytes, None, password, &limits, bundled_fonts()) {
        Ok(doc) => Ok(Some(doc)),
        Err(Error::WrongPassword) => Ok(None),
        Err(e) => Err(e),
    }
}
```

- **Time.** The file says how often its password is hashed. Office writes 100,000 rounds, about 15 ms
  on an arm64 Mac; the most the format allows, 10,000,000, take 1.4 s there with SHA-512
  and longer on slower machines. Run it off the UI thread with a `Cancel` token. A previewer of files
  from strangers lowers `Limits::max_spin_count`.
- **A wrong password, encryption that is not read and a damaged file** are three errors. A changed
  agile file is found by its checksum. Standard encryption has none: a change is found only when it
  breaks the package.
- **A workbook nobody chose a password for** can be encrypted with a fixed one,
  `encrypted::DEFAULT_WORKBOOK_PASSWORD`. Try it before you ask.
- `encrypted::unlock` answers the package itself, for the readers beside `preview`, and a `Key` that
  opens the file again without the password.
- **Saving.** `encrypted::relock` encrypts an edited package for the file it came from, with that `Key`
  and the cipher, hash and rounds the file has. The key is kept, not the password, so the salt of the
  password stays; an agile file gets a new content key, a new salt and IVs of the content and a new
  checksum. Where something else than the password opens the file too, such as a certificate, the content
  key stays. Setting, changing or removing a password is not offered.
- **Beside the package** an encrypted file can have streams of its own, such as the property streams with
  title and author that some programs write for a file list. They are not encrypted, and saving leaves
  them as they are: after an edit of the title they still show the old one.

`amba-office-session` does all of this for files on a disk: `unlock::try_password` once, and every
view, edit and undo works as without a password. Files, undo copies and temporary files are encrypted.
A locked file answers `OpenError::LockedPackage`, code `package_encrypted`.

- **No write takes a password off unasked**, also not `Session::replace`. It is refused with the code
  `crypto_copy_unprotected` until the person agreed: `WriteMeta::with_unprotected(true)`, and for a copy in
  a newer format `CopyOptions::with_unprotected(true)`. The default password of a workbook counts as none:
  `unlock::has_chosen_password` says whether a write would be refused. An `.xls`, `.doc` or `.ppt` whose
  encryption cannot be read counts as protected. One of over 200 MB, or with damaged tables or damage before
  the place that says that it is encrypted, cannot be told from a plain file and is written over.
- **Undo.** An undo of a write that changed or removed the password brings the old one back. When another
  program did that after the write, the file stays with the password it has now, or with none.
- **Your revision store** gets the encrypted bytes. The summary and the cells of a change are text of the
  file, so for a file with a password (`NewRevision::protected`) the summary is a neutral sentence and
  there are no cells. A store that keeps its records in memory only, or encrypts them, answers `true` in
  `RevisionStore::takes_protected_content` and gets both. `WriteMeta::reason` is yours and passed on as
  it is.
- **A host that writes files itself** decrypts with `unlock::plain` and encrypts with `unlock::relock`.
  `unlock::key_for` is for `.xls`, `.doc` and `.ppt` only and refuses a package, code `package_key`.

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

### Viewer: drawing pages yourself

A file browser that paints pages on a canvas (a webview, for instance) asks for display
lists instead of pixels and draws them with an AMBD painter. The calls:

```rust,ignore
use amba_office::preview::{Document, Limits};

let mut doc = Document::open(&bytes, Some("report.docx"), &Limits::page())?;
// Size the scroll area first: no layout.
let sizes = doc.page_sizes()?;
// sizes.count (None when unknown), sizes.count_exact, sizes.default (points),
// sizes.sizes (page by page, empty means every page is sizes.default).

// Then each page as it scrolls into view.
let page = doc.page_display(3)?;
// page.ambd: the encoded list; page.width / page.height in points;
// page.simplified; page.fonts: the fonts its text is drawn with.
for font in &page.fonts {
    if let Some(bytes) = doc.font_data(font) {
        // send bytes, font.family, font.weight and font.italic to the webview
    }
}
```

- `page_display(i)` returns the same pages as `render_page(i)`, with the same errors,
  limits, deadline and cancel behaviour: a Word document is laid out up to page `i` only, a
  deck gives its slides, a workbook the printed pages of its first visible worksheet.
- Workbooks: `sheets()` lists the visible worksheets (hidden ones left out) with their
  printed page count and paper size; it reads the whole workbook and plans every visible
  sheet. `sheet_page_display(sheet, i)` draws page `i` of `sheets()[sheet]`. The workbook is
  read once and each sheet planned once per `Document`, so keep the `Document` while the
  user pages through it.
- `page_sizes()` reads no layout: a Word document's first section size and the page count
  the saving application stored (not exact), or exact sizes once a call laid it out in full;
  a deck's slide size and exact count; a workbook's first sheet paper, with `count: None`
  until that sheet is planned (`sheets()` gives exact counts).

**Fonts.** The painter names each glyph run's font as a CSS font string,
`[italic ]<weight> <size>px "<family>"`. Before painting a page, register every
`FontUse` in `page.fonts` that is not registered yet:

```js
const face = new FontFace(font.family, bytes, {
  weight: String(font.weight),
  style: font.italic ? "italic" : "normal",
});
await face.load();
document.fonts.add(face);
```

The family must be exactly `FontUse.family`, with the matching weight and style, or the
canvas falls back to another font and the text no longer lines up with the layout.
`font_data` returns the whole file of the face the layout used; bundled faces are
single-face files. A face from a collection (bytes starting with `ttcf`) comes back as the
whole collection, which a browser may not load; the canvas then uses its own fallback.
`FontUse.synthetic_bold` or `synthetic_italic` means the bytes are a regular or upright face
the layout emboldened or slanted; registering it as weight 400 or style `normal` instead lets
the browser synthesise the style. The `amba-office-render` package's `registerFonts` does this
when it is given the `FontUse` fields (`synthetic_bold`, `synthetic_italic`).

**Version check.** `page.ambd` starts with the magic `AMBD` and a little-endian `u16`
format version: the lowest that holds the page, never above
`amba_office::display::codec::VERSION`. A painter refuses a version above the newest it
reads; ship the painter and the crate together, or check the version before painting and
fall back to `render_page` pixels.

**Select, copy and find.** A painted page has no DOM text, so `amba-office-render`'s
`PageViewer` builds a text model from each page's glyph runs (graphemes in paint order, boxed
at the painter's pen positions) and does selection and find itself: drag, double click (word)
and triple click (line) select across pages; Cmd/Ctrl+C on the focused viewer copies plain
text (`getSelectionText()`, `selectAll()`, `clearSelection()`); `find(query, { caseSensitive,
wholeWord })` searches page by page (`findprogress` events), highlights matches on an overlay
and steps with `findNext()` / `findPrev()`. Pages not in view are searched through the host's
optional `fetchText(index, signal)` (plain page text the host already has) or, without
it, by fetching and decoding their display lists, two at a time.

**Workbooks as a grid.** Instead of printed pages, `amba-office-render`'s `GridViewer` shows a
worksheet as a read-only spreadsheet grid. The host gives it three things from the crate:
`sheet_layout_json(sheet)` (the sheet's `xlsx::view::SheetLayout` as camelCase JSON: axis
runs, frozen pane, merges, default sizes; pass it to the webview as is and `JSON.parse` it
there), `sheet_tile(sheet, rows, cols)` for its `fetchTile(rows, cols, signal)` (AMBT v1 bytes;
the viewer asks for half-open `[start, end)` blocks of 64 rows × 32 columns, at most 3 at a
time, aborting those that scroll away), and the faces of `sheet_fonts(sheet)` with
`font_data`, registered through `registerFonts` as for pages. `sheets()` gives the names for
a tab strip (`SheetTabs`, or the host's own); switching sheets is `grid.reset(layout)`, and a
grown or completed layout of the same sheet (progressive read, below) is
`grid.updateLayout(layout)`. Click,
drag and shift-click select, Cmd/Ctrl+C copies the shown text as TSV, and
`find(query, { caseSensitive, wholeCell })` uses the host's optional `findCells(query, opts,
signal)` (backed by `sheet_find`) to search the whole sheet; without it, it searches only the
tiles already loaded and says so (`loadedOnly: true`). `sheet_find` returns
`SheetMatches { cells, truncated }`: the callback resolves to `cells` as `[row, col]` pairs.

**Find in pages.** `page_text(i)` (and `sheet_page_text(sheet, i)` for a workbook) returns
the plain text of the page `page_display(i)` draws: its glyph runs' text in paint order, a
newline between lines and a space between runs of one line that a clip boundary or a gap
separates (over 0.1 em, so neighbouring cells of a printed row stay apart; over 0.25 em
between a letter and a letter or digit, so a word split by a font change stays whole). The
render-ts text model uses the same rule. It costs
less than `page_display` (no encoding, no font list) and serves a viewer's find without
shipping display lists; same errors, limits, deadline and cancel behaviour.

### Viewer: a workbook grid

A viewer that shows a workbook as a scrolling grid of cells (not printed pages) takes the
sheet's geometry once, then AMBT tiles (`amba_office::xlsx::tile_codec`) for the rows and
columns on screen:

```mermaid
sequenceDiagram
    autonumber
    participant W as Webview (GridViewer)
    participant H as Your host command
    participant D as preview::Document
    H->>D: Document::open(bytes, name, limits)
    W->>H: sheets, fonts, layout
    H->>D: sheet_names() · sheet_fonts(s) · font_data(f) · sheet_layout_json(s)
    D-->>W: names, faces, layout JSON (head only on a large sheet)
    loop every 64 × 32 block in view, ≤ 3 at once
        W->>H: fetchTile(rows, cols)
        H->>D: sheet_tile(s, rows, cols)
        D-->>W: AMBT bytes → decode → paint
    end
    Note over W: scrolling away aborts blocks that left the view
    H->>D: sheet_complete(s) (or a SheetLoader on a worker)
    H-->>W: grid.updateLayout(exact layout)
    H->>D: prefetch_layouts() → every tab switch is a cache hit
```

```rust,ignore
use amba_office::numfmt::Locale;
use amba_office::preview::{Document, FindOptions, Limits};

let mut doc = Document::open(&bytes, Some("book.xlsx"), &Limits::page())?;
let names = doc.sheet_names()?;            // visible sheets (cheap); `sheet` below indexes this
doc.set_locale(Locale::ViVn);               // number formats of tiles and find (default en-US)
let layout_json = doc.sheet_layout_json(0)?; // hand to the webview as is (may be partial)
let fonts = doc.sheet_fonts(0)?;            // register before painting tiles
let tile: Vec<u8> = doc.sheet_tile(0, 0..100, 0..20)?; // AMBT bytes
// After the first paint: the whole sheet, then its JSON to `grid.updateLayout` in the webview.
let exact = doc.sheet_complete(0)?;
let exact_json = doc.sheet_layout_json(0)?; // "complete": true
let found = doc.sheet_find(0, "total", FindOptions::default())?;
// found.cells: (row, col) row-major; found.truncated past Limits::max_find_results
```

- `sheet` is an index into `sheet_names()` (the same list as `sheets()`): hidden sheets and
  chart sheets are skipped. Past the
  last one is `Error::OutOfRange`; a file that is not a workbook is `Error::Unsupported`.
  The tile header and the layout JSON carry that same index.
- `sheet_layout(sheet)` is `amba_office::xlsx::view::sheet_layout` of the sheet
  (`preview::SheetLayout`, `AxisRun`, `Frozen`, `CellRange` are re-exported).
  `sheet_layout_json(sheet)` serialises it camelCase with `sheetNames` (the visible sheets),
  `sheetIndex` and `date1904` beside its fields.
- `sheet_tile(sheet, rows, cols)` is `tile_codec::encode_tile` of the window (end
  exclusive, cut at 65,535 rows or columns). The workbook's parsed sheets and resolved
  styles (one table per locale) are kept, so later tiles only encode.
- **Progressive read.** The first `sheet_layout` or `sheet_tile` of a sheet reads its head
  only: 2,048 rows past the rows asked, at least `Limits::max_thumb_cells` cells, then the
  read stops without inflating the rest of the part (the 100 MB workbook of
  `examples/preview --bench`: first tile about 7 ms, the whole sheet about 4 s). `sheet_layout` then
  returns `GridLayout { complete: false, rows_read: Some(n), .. }` (JSON `complete`,
  `rowsRead`): `last_row` is a lower bound and the merges the file writes after its cells
  are missing. A tile past the head grows it (twice the rows or more), or reads the whole
  sheet once that is past half of the rows `<dimension>` declares. Tiles of a head carry
  cells, styles and sizes, but not merges, conditional formats or hyperlinks, and formulas
  without a cached value show nothing; fetch them again when the sheet is complete.
- After the first paint the host reads the whole sheet: `sheet_complete(sheet)` (blocking,
  returns the exact `SheetLayout`), or off the document so tiles keep coming from the head
  meanwhile: `doc.sheet_loader(sheet)?` gives a `Send` `SheetLoader`; run `loader.load()`
  on a worker thread, then `doc.finish_sheet(loaded)?` returns the exact layout. Then hand
  `sheet_layout_json(sheet)` (now `complete: true`) to the webview's
  `grid.updateLayout(layout)`: scroll, zoom, selection and find stay, and the
  tiles on screen are fetched again (the old ones stay painted until then). A partial layout
  that grew (`sheet_layout_json` after tiles further down) goes to `updateLayout` too; with
  `complete: false` it keeps the tiles it has. A deadline or cancel that stops the
  full read leaves the head in place. `sheet_find` reads the whole sheet first;
  `sheet_fonts` on a head lists the fonts of every cell style of the workbook (a superset),
  and the conditional-format variants only once the sheet is complete.
- `sheet_find(sheet, query, opts)` matches the text a tile shows (number formats in the
  document's locale, `General` numbers shortened to the column, values a conditional format
  hides left empty), case-insensitive unless `opts.case_sensitive`, containing the query
  unless `opts.whole_cell`. At most `Limits::max_find_results` (default 10,000) cells.
  See "Find and range stats" below for pages, the whole workbook and stats.
- Every call honours the limits, the deadline and the cancel token; a call they stop returns
  the error and drops the kept workbook, never a partial tile or match list.
- `sheet_names()` reads no sheet. `sheets()` plans every visible sheet to count its printed
  pages, so it reads every sheet in full; a sheet that cannot be planned (a print area that
  would print more than 5,000 pages) is listed with `SheetInfo::pages_error` set and
  `pages` 0 instead of failing the list. `sheet_page_count(sheet)` plans one sheet on demand
  and keeps the count (or the error).

**Switching sheets.** The document keeps, per sheet read in full, the whole sheet (all
sheets together up to 8 million cells, least recently used dropped first; the workbook
itself keeps only 3 parsed sheets), its exact layout and layout JSON, and its `sheet_fonts`
list. A second `sheet_layout_json(s)` or `sheet_fonts(s)` of such a sheet takes
microseconds, and its tiles come from the kept sheet. Partial layouts (a head) are not kept;
the locale changes neither. The recommended flow for a tab strip:

1. On open: `sheet_names()` for the tabs, then the first sheet as above (layout, fonts,
   tiles, then `sheet_complete` or a `SheetLoader`, then `updateLayout`).
2. After the first paint: `doc.prefetch_layouts()?` gives a `Send` `LayoutPrefetch` of every
   sheet whose layout is not kept yet. Run it sheet by sheet on a worker thread (below), or
   in one batch: `prefetch.run()` (it reads each sheet in full with its layout, fonts and
   drawings, honouring the deadline and cancel token the document had; a stopped run keeps
   nothing), then `doc.finish_prefetch(done)?`. Every later switch is then a cache hit.
3. On a switch: `sheet_fonts(s)` (register the new ones), `sheet_layout_json(s)`, and the
   webview's `grid.reset(layout)`. With the layout's `sheetIndex`, `GridViewer` keeps each
   sheet's decoded tiles (one LRU for all sheets), scroll position, zoom and selection, so
   switching back repaints at once with no tile fetch; a sheet not shown before keeps the
   old frame up until its first tile arrives. If the layout came back `complete: false`
   (the prefetch has not reached it), go on as for the first sheet.
4. Ask for page counts only where they are shown: `sheet_page_count(s)`.

**Prefetch sheet by sheet.** A batch `run()` holds every sheet until the last is read, and a
tab clicked meanwhile reads its sheet again under the document lock, beside the prefetch. The
step API takes the lock for one cheap call per sheet and lets the clicked sheet go first:

```rust,ignore
use amba_office::preview::{Document, LayoutPrefetch, Prioritized};
use std::sync::{Arc, Mutex};

// `docs: Arc<Mutex<Document>>`, the host's shared document. After the first paint:
let mut prefetch: LayoutPrefetch = docs.lock().unwrap().prefetch_layouts()?;
let queue = prefetch.queue(); // a Send + Clone handle for the UI side
let worker_docs = Arc::clone(&docs);
std::thread::spawn(move || {
    // Read one sheet without the lock, then take it to keep that sheet only.
    while let Some(step) = prefetch.run_next() {
        let Ok(sheet) = step else { break };  // stopped (cancel, deadline) or unreadable
        let taken = worker_docs.lock().unwrap().finish_prefetched_sheet(sheet); // microseconds
        // Ok(false): the document read that sheet itself meanwhile; its own entries stay.
        notify_ui(taken);
    }
});

// On a tab click (UI side):
match queue.prioritize(clicked) {
    Prioritized::Next => {}          // the worker reads it next: wait for its step
    Prioritized::InFlight => {}      // being read now: wait for that step, do not read it again
    Prioritized::NotQueued => {}     // kept already, or not prefetched: ask the document
}
```

- `run_next()` reads the next sheet (layout, fonts and drawings in the document's locale at
  `prefetch_layouts` time) and returns `None` when the queue is empty. The first step opens
  the workbook. A step stopped by the deadline or the cancel token returns the error and puts
  its sheet back at the front; a sheet that cannot be read is dropped from the queue with its
  error.
- `finish_prefetched_sheet(step)` keeps the step's whole sheet (within the cell budget), its
  layout, fonts and drawings, skipping what the document already has, and returns whether it
  took the layout. `finish_prefetched_sheet_kept(step)` does the same and returns a
  `FinishedSheet` with `layout_taken` and `kept` (the whole sheet fits in the budget beside
  the sheet in use, older kept sheets dropped for it if needed). A sheet not kept still has
  its exact layout and what its whole read found after the cells (merges, conditional
  formats, computed values); its tiles read the sheet's first rows down to the tile with
  those, equal to the whole sheet's tiles. Only a sheet whose conditional formats evaluate
  formulas is read in full again for its tiles. `finish_prefetch` does the same per sheet and counts the sheets taken.
- `prioritize(sheet)` (on the prefetch, or on a `PrefetchQueue` from `queue()` while a worker
  owns it) moves a sheet to the front of the queue. On a click, call it first: for `Next` or
  `InFlight` wait for that step's `finish_prefetched_sheet` before `sheet_layout_json(s)`
  (then a cache hit) instead of calling `sheet_layout_json` at once, which would read the
  same sheet again under the lock and compete with the step for the CPU. For `NotQueued`
  call the document as usual. `queue.in_flight()` and `queue.pending()` show the state.

**Charts, pictures and shapes.** `sheet_drawings(sheet)` returns what the sheet's drawing part
anchors: charts (drawn from their cached values, or the workbook's cells for a series without
a cache), pictures, text boxes, lines and groups, each drawn by the crate into an AMBD display
list at its size on the sheet's grid. A sheet whose visible cells are almost empty (charts
and slicers over hidden pivot columns) shows nothing without them.

```rust,ignore
let drawings = doc.sheet_drawings(0)?;       // SheetDrawings { drawings, fonts }
for d in &drawings.drawings {
    // d.kind (Chart, Picture, Shape), d.from / d.to (CellPoint: row, col, dx, dy in CSS px),
    // d.width, d.height (CSS px at zoom 1), d.native, d.ambd (AMBD bytes, points)
}
for f in &drawings.fonts { let bytes = doc.font_data(f); /* register as for pages */ }
let json = doc.sheet_drawings_json(0)?;      // the same, camelCase, `ambd` in base64
```

- Anchors need the exact row heights and column widths, so the first call reads the whole
  sheet if only its head is read (as `sheet_complete`). Ask for drawings after the complete
  layout; `GridViewer` does (its `fetchDrawings` is called once per sheet, with a complete
  layout only).
- The JSON is `{"sheetIndex", "drawings": [{"id", "name", "kind", "from": {"row", "col",
  "dx", "dy"}, "to", "width", "height", "native", "ambd"}], "fonts": [{"family", "weight",
  "italic", "syntheticBold", "syntheticItalic", "face"}]}`: the shape `GridViewer`'s
  `fetchDrawings(signal, sheetIndex)` resolves to (parsed or as the string). `to` is null for
  a one-cell or absolute anchor. Answer for the `sheetIndex` the viewer passes, not the sheet
  the host shows now: a fast tab switch then cannot get another sheet's drawings.
- Fonts: chart labels and text boxes are laid out with the document's `FontLibrary` in the
  document's locale. `SheetDrawings::fonts` lists their faces as `FontUse`, apart from
  `sheet_fonts` (which stays the cell styles' fonts and never reads drawings); register each
  with `font_data`, under its family, weight and style, as for pages. The JSON's `fonts`
  names the same faces for a webview that registers them through the host: each entry is a
  serialised `FontUse` (`face` is the face's index in the document's font library, since
  0.9.0), so a font command deserialises the entry it gets back and answers `font_data`,
  without calling `sheet_drawings` again:

  ```rust,ignore
  let font: FontUse = serde_json::from_str(&entry_json)?; // an entry of the JSON's `fonts`
  let bytes = doc.font_data(&font);
  ```
- The answer is kept per sheet: a switch back takes microseconds. `set_locale` with another
  locale drops it (chart number formats and labels follow the locale). `prefetch_layouts`
  fills it too: on the bench's sheet of 11 charts, a picture and a text box, the drawings take
  about 11 ms cold and 0 ms kept, and a prefetch step of that sheet (layout, fonts and
  drawings) about 8 ms in release.
- A metafile picture the crate does not draw and a chart type it does not draw come as
  stand-in boxes (`native` false). At most 200 drawings per sheet.
- Honours the limits, the deadline and the cancel token, cold and kept.

In a dev build of the host, compile the crate optimised; unoptimised it is about 25 times
slower (a layout that takes 190 ms in release took 4.8 s in debug):

```toml
[profile.dev.package.amba-office]
opt-level = 3
```

**Pairing and versions.** AMBT tiles and the layout JSON have a wire format version,
`amba_office::xlsx::tile_codec::TILE_FORMAT_VERSION` (also `preview::TILE_FORMAT_VERSION`),
bumped with every change a renderer must know about; `sheet_layout_json` carries it as
`formatVersion` (0.9.0 on). `amba-office-render`'s `GridViewer` compares it with its own and
throws `TileFormatError` ("expects tile format N, got M: upgrade crate and render together")
when they differ, so ship the crate and the package from matching releases. The tile
header's `version` stays 1 (the version is not in tiles: hosts fetch the layout first, and a
new header field would break older decoders). A host with its own tile decoder checks
`formatVersion` the same way.

**Grid fonts.** A grid writes each cell style's CSS font as
`[italic ][bold ]<px>px "<font name>", <stand-ins>, <fallback>`. `sheet_fonts(sheet)` lists
the distinct fonts the sheet's cell styles name in that form: `family` is the style's font
name as the tile carries it (`"`, `\`, `;`, `{`, `}`, `<`, `>` removed, trimmed), `weight`
700 for bold and 400 otherwise, `italic` as the style says. Each comes with the face the
document's `FontLibrary` resolves for that name and style (Carlito for Calibri with the
bundled fonts), the face page layout uses for it. Register `font_data(font)` under
`font.family` with that weight and style, exactly as for pages; the grid's first family then
finds the layout's face. When the sheet has conditional formats or table styles (which can
turn bold or italic on per cell) every bold and italic variant of each name is listed.

#### Find and range stats

Find searches the text a tile shows (see `sheet_find` above) on several threads
(`FindOptions::threads`: 0, the default, is one per core up to 8; 1 stays on the calling
thread; wasm builds use 1). Text from the shared strings table is matched once per string,
and the document keeps the workbook's lowercased strings and the last answer, so asking the
same question again (the next/previous buttons of a find bar) costs nothing. The deadline
and the cancel token stop a search within a few milliseconds.

```rust,ignore
use amba_office::preview::{CellRange, FindOptions};

// The first hits fast, then the rest a page at a time.
let mut page = doc.sheet_find_page(0, "total", FindOptions::default(), (0, 0), 100)?;
while let Some(from) = page.next {
    show(&page.cells);
    page = doc.sheet_find_page(0, "total", FindOptions::default(), from, 1_000)?;
}
show(&page.cells);

// Every visible sheet in order: (sheet, row, col), sheet as in `sheets()`.
let all = doc.workbook_find("total", FindOptions::default())?;
let first = doc.workbook_find_page("total", FindOptions::default(), (0, 0, 0), 100)?;

// A status bar's stats over the whole sheet, not only the tiles loaded.
let json = doc.sheet_stats(0, CellRange::parse("B2:B1048576").unwrap())?;
// {"sum":…,"count":…,"numericCount":…,"average":…|null,"min":…|null,"max":…|null}
```

- `sheet_find_page(sheet, query, opts, from, limit)` returns at most `limit` matches from
  cell `from` on and `next`, the next match (pass it as `from`); `None` when no match is left.
  Pages add up to `sheet_find`'s list in the same order.
- `workbook_find` / `workbook_find_page` search the visible sheets in order, each as
  `sheet_find` does. A sheet the document keeps is searched as kept; another is read in full
  and kept only if it fits the cell budget beside the sheet in use, so a workbook find never
  pushes out the sheet on screen. A page stops reading sheets once it is full.
- `sheet_stats(sheet, range)` follows render-ts `tileStats`: hidden (and filtered) rows and
  hidden columns are left out; `count` counts cells with any value; only cells holding a
  number are summed (text such as `"12"` is not); `average`, `min` and `max` are `null`
  without one. render-ts types the JSON as `SpreadsheetRangeStats`.
- All of them read the whole sheet first (as `sheet_complete`) and honour the deadline and
  the cancel token.

### Host patterns

What a host file browser running the viewer settled on:

- **One round trip per page.** Send a page's fonts and its AMBD bytes in one
  `tauri::ipc::Response`, framed as a little-endian `u32` length, that many bytes of the
  page's `FontUse` list as JSON, then the AMBD bytes. In the webview `splitFramedPage(buf)`
  (render-ts) returns `{ meta, ambd }`: register the fonts in `meta` that are new, then hand
  `ambd` to `fetchPage`.
- **Font handles.** `FontUse` serialises with serde (camelCase, with its `face`) and
  deserialises back, so a host can send each font's JSON to the webview and take it back in
  its font command for `font_data`; the `fonts` of `sheet_drawings_json` are already in that
  form. A host that prefers its own table index → `FontUse` per document still can.
- **Copy on macOS.** In a webview, ⌘C may be taken by the app's native Edit menu before the
  page sees it. Wire Edit > Copy to `getSelectionText()` of the focused viewer: plain text
  for `PageViewer`, TSV for `GridViewer`.
- **One `Document` per open file.** Keep it behind a `Mutex` in the host's state (calls
  need `&mut`, and the workbook and plan it keeps make later calls cheap) and run calls on a
  blocking thread. Give it a `Cancel` (`doc.set_cancel(Some(&cancel))`) and keep a clone
  outside the lock: on close, `cancel.cancel()` first, so a call still holding the lock
  stops at its next check, then drop the document.
- **Count changes.** With `pageCount: null` the viewer grows the count as pages arrive and
  truncates it at the first `null` page. Listen to `countchange` (`{ count, exact }`), which
  fires after `pageCount()` already returns the new count, rather than reading it right
  after `fetchPage` resolves.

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
| `encryption` on top (the module by itself with its crates, measured 2026-12-25; less with `pdf`, whose lopdf brings AES too) | ≈ 0.03 MB |

The crate uses zip 9; a host on zip 4.6 links both (about 0.05–0.08 MB). Gating the edit and
gate side saves nothing: link-time optimisation already drops what a preview does not call.

## Moving to 0.14

The engine alone needs no change, but for workbooks that are set to manual calculation (below).

| Where | What to do |
|---|---|
| An app on Tauri 2 | Take the next `amba-office-tauri` and `amba-office-vue` together: the editors of one do not go with the other's older version. |
| `.doc` and `.ppt` files your app opens another way | The editors of the plugin open and edit them now, with its feature `legacy`. Open them with `viewer` to show them only. |
| Permissions of the plugin listed one by one | Add `allow-pick-picture`, or the editors cannot insert a picture from a file, and `allow-word-export-pdf` and `allow-deck-export-pdf` for the PDF of documents and decks. |

Workbooks that are set to manual calculation keep the values of their formulas after an edit: see
[Workbooks that are calculated by hand](#workbooks-that-are-calculated-by-hand). A host that reads values after its edits
applies `Op::Calculate` first where `RecalcStats::values_wait` is true.

## Moving to 0.13

`.csv` and `.tsv` files are edited like a sheet. The engine alone needs no change.

| Where | What to do |
|---|---|
| `Cargo.toml`, a host with its own session | Take `amba-office` 0.13 and `amba-office-session` 0.4 together. |
| `csv_view::CsvView::open` of the session | It is `delimited::DelimitedView::open` of the engine and takes the bytes and `ViewOptions`. `from_text` is as before. |
| An app on Tauri 2 | Take `amba-office-tauri` 0.2 and `amba-office-vue` 0.6 together: the editors of one do not go with the other's older version. |
| Delimited files that are not UTF-8 | The plugin reads them by the language of the page, no longer always as Windows-1258. `Builder::legacy_text` fixes the encoding. |
| Delimited files your app only shows | The editors of the plugin edit them now. Open them with `viewer` to show them only. |
| Your own sheet host, if you like | Give the slot `footer-file` a button for the delimiter and the encoding, and leave out `fill`, `previewFill` and `putCells` for such a file. |

## Moving to 0.12

What a host changes when it goes from 0.11 to 0.12, in the session and the two npm packages. The engine alone needs no
change. The changelogs have the reasons.

**A host with its own session**

| Where | What to do |
|---|---|
| `Cargo.toml` | Take `amba-office` 0.12 and `amba-office-session` 0.3 together. |
| `amba-office-session` with `default-features = false` | Add those of `pdf`, `legacy` and `encryption` that you need. Before, they were always in. Without one, what needs it is refused with a code ([Features](#features)). |
| When the last viewer of a file goes, if you like | Call `Session::cancel_reads`, then `close`. Reads that are going on answer `SessionError::Cancelled`. |
| Huge files, if you like | Set `Limits::with_document_xml_bytes`, `with_document_pages`, `with_deck_slides` or `with_read_time`, and show a text for the codes `document_too_large`, `document_too_long`, `deck_too_long` and `read_timeout`. |
| Long decks, if you like | Answer `firstSlides` of the slide editor's port with `Session::deck_layout_first`. |

**A host with the npm editors**

| Where | What to do |
|---|---|
| `package.json` | Take `amba-office-render` 0.6 and `amba-office-vue` 0.5 together. |
| Tests and scripts that press controls of the Word and slide editors | Open the tab first (`tool-tab-insert`). Controls of the other tabs are in the page and hidden. |
| Slides: `slides-insert`, `slides-insert-menu`, `slides-insert-off` | Open the tab Insert. `slides-insert-picture`, `slides-insert-table-3x4` and `slides-insert-chart-bar` are as before; the last two are in the menus of `slides-insert-table` and `slides-insert-chart`. |
| Slides: `slide-format-bar` | `tool-bar-home`. Its commands are grey while no text is being typed. |
| `slides-help`, `fb-help` in the Word and slide editors | `tool-tabs-help`. |
| Styles for `wpv-toolbar`, `sdv-toolbar` | `office-tool-tabs`, the toolbar of all editors. |
| Context menus found by their role | Entries that can be chosen are `menuitemcheckbox`. |
| Texts of your own | Name keys with the Mac's signs only (`⌘Z`); others read `Ctrl+Z`. A sheet host with its own `text` passes them through `systemKeys`. |
| All texts of your own (`WordMessages`, `SlideMessages`, `SheetMessages`) | Add the new keys; the compiler names them. |
| Your own cell menu from `EditOps` | Add a label for `fmt_underline`. |
| Your own bar over a sheet | Nothing: it stays. The new `SheetToolbar` can take its place. |

**An app on Tauri 2** can leave its own commands and ports out: `amba-office-tauri` has the files, and `OfficeEditor` of
`amba-office-vue/tauri` takes a path and shows the editor ([guide](../vue/docs/TAURI.md)).

## Moving to 0.11

What a host changes when it goes from 0.10 to 0.11, in the engine, the session and the two npm packages. The
changelogs have the reasons.

**It does not compile, or shows another number, without these**

| Where | What to do |
|---|---|
| Rust, `match` on `numfmt::Locale` | Match on `locale.language()`. `Locale::EnUs` and `Locale::ViVn` are still values to pass. |
| Rust, `Locale::group()` | It is an `Option<char>`. |
| Rust, `SlideOptions` and `DeckPdfOptions` written out in full | Add `numbers: None`, or `..Default::default()`. |
| Rust, a paste written with `edit_cells` | Set `CellEdit::pasted`. Without it `454,800` is read as if it were typed. |
| Commands between page and engine | A `locale` is a tag or `{ language, numbers }`: take it as `Locale`, not as a text, and pass it on as it is. |
| The same, for written and pasted cells | Pass on `numbers` (`CellEdit::numbers`, `PasteCell::numbers`). Without it a redo after the signs changed can write another number. |
| Page, texts the host keeps (`OwedCellText`) | Keep `numbers` with them. |
| Page, `SelectionStatsBar` | Give `@copied` to `copied` of `useSheetStats`. Without it a copied `12,345` is pasted as 12345 in Vietnamese. |
| Page, `FilterRuleForm` | Its number fields give texts, as they were typed. |

**Files with a password**

| Where | What to do |
|---|---|
| Error codes | `package_encrypted` stands for `xlsb_encrypted` and `ppt_encrypted` of encrypted packages: it needs a text. |
| A write that would take the password off | It is refused with `crypto_copy_unprotected`. Ask the person, then set `WriteMeta::unprotected`. |
| `unlock::key_for` | An encrypted package is an error with the code `package_key`, not `None`. |
| A `RevisionStore` | It gets no text of a file with a password, unless `takes_protected_content` answers `true`. |
| `PasswordPrompt` with a `text` of the host | Two more keys: `office_password_checking` and `office_password_damaged`. `unlock` gets an `AbortSignal` as its second argument. |
| A build without encryption | Leave the feature `encryption` out; it is on by default. |

**For agents that write operations:** a `;` between the arguments of a formula is stored as `,`. Beside a comma that
could be a decimal sign the operation is refused, with the way to write it.

To show an English page with `1.234,5`, pass a locale with `numbers`. A host that gives a language alone gets the signs of
Vietnamese for `vi` and of US English for every other one, in cells and in statistics.

To show and save today's values of `TODAY()` and `NOW()`, give the session a clock (`Ports::with_clock`). Without one
nothing changes.

## Features

| Feature | Default | What it adds |
|---|---|---|
| `bundled-fonts` | yes | Metric twins of Calibri, Cambria, Arial, Times New Roman and Courier New (about 7 MB). `text::FontLibrary::bundled()` lays out text in those families with Office's widths. |
| `fallback-fonts` | yes | Noto Sans and Fira Mono (about 2.2 MB): the faces every missing family falls back to. Without it the library starts empty and the host adds faces (see [Fonts](#fonts)). |
| `pdf` | yes | PDF output (`display::pdf`, `PagedDocument::to_pdf`, `pptx_layout::pdf`, sheet PDFs, `preview::Document::to_pdf`) and its dependencies lopdf and allsorts. |
| `legacy` | yes | The binary formats `.doc`, `.ppt`, `.xls` and `.xlsb`: `doc`, `ppt`, `xls`, `xlsb`, `offcrypto`, `odraw`, the binary gates and the edit entry points for them. |
| `encryption` | yes | Password-protected `.docx`, `.xlsx`, `.pptx` and `.xlsb`: `encrypted`, and `preview::Document::open_with_password` for them. |
| `test-support` | no | Test helpers for the AMBA app. Do not use it. |

`amba-office-session` has the first five too, on by default. A host with fonts of its own turns the two of them off
in both crates: one dependency that still asks for them brings them back. Without `pdf`, `legacy` or `encryption`
the functions of the session stay, and what needs one is refused with the code `pdf_not_in_build`,
`legacy_not_in_build` or `encryption_not_in_build`; `left_out()` names those a build is without.

```toml
amba-office = { version = "0.13", default-features = false, features = ["pdf", "legacy", "encryption"] }
amba-office-session = { version = "0.4", default-features = false, features = ["pdf", "legacy", "encryption"] }
```

The licences of the fonts ask that their texts come with each copy, so an app that ships the fonts
shows them: `amba_office::fonts::LICENCES` has names and texts, for the features in the build.

`default-features = false` with `bundled-fonts` off but `fallback-fonts` on behaves as
before: those families fall back to Noto Sans, so pages and PDFs still render, with different
line breaks. The grid of a sheet keeps its geometry in every build: for Calibri, Cambria, Arial,
Times New Roman and Courier New the crate has the widths of the letters as numbers, so column
widths are the same without the fonts, and so are the automatic row heights but for a rare
wrapped text that breaks into a line more or less. Pages, slides, charts and printed sheets are laid
out with the faces of the `FontLibrary`; a face with the widths of the Office font keeps their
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
