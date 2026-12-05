# Integrating amba-office

This guide shows how to use the crate in your own program. Everything here uses only the
public API, the same API the AMBA desktop app uses.

## Add the crate

The crate is not on crates.io yet. Point to a checkout:

```toml
[dependencies]
amba-office = { path = "path/to/amba-office" }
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

## Features

- `bundled-fonts` (default): metric twins of Calibri, Cambria, Arial, Times New Roman and
  Courier New (about 7 MB). `text::FontLibrary::bundled()` lays out text in those families
  with Office's widths.
- `--no-default-features` (`default-features = false`): a smaller build. Those families fall
  back to Noto Sans, so pages and PDFs still render, with different line breaks.
- `test-support`: test helpers for the AMBA app. Do not use it.

## Stability

The README's [feature matrix](../README.md#stability) labels each area:

- **stable**: xlsx read, streaming view, number formats, styles and tiles; gated in-place
  edits of xlsx, docx and pptx.
- **preview**: legacy `.xls` and `.doc` (read, edit, save), PDF output.
- **experimental**: legacy `.ppt`, `.xlsb`, `.ods`, recalculation, docx and pptx page layout.

Before 1.0 a minor release may break the API ([POLICY.md](POLICY.md)). Items marked
`#[doc(hidden)]` are internal and can change at any time.
