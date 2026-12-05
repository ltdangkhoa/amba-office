# amba-office

A Rust office core for **xlsx, docx and pptx**: format-preserving, in-place edits of existing
files behind a verification gate, a streaming xlsx reader for viewers, binary tiles for canvas
grids, and Excel styles and number formats (including vi-VN).

> **Status: 0.1, API not yet stable.** The crate grew inside the AMBA desktop app and lives in
> its own repository, `github.com/ltdangkhoa/amba-office`. Before 1.0 a minor release may
> break the API (see [docs/POLICY.md](docs/POLICY.md)). The stability of each area is listed
> under [Feature matrix](#feature-matrix).

## What it is

- **Edit, do not rewrite.** An edit opens the OOXML package, parses only the parts an operation
  must change, re-serialises those parts, and copies every other zip entry raw. Parts the crate
  does not understand (charts, pivot caches, custom XML, extensions) stay byte-identical.
- **A gate before every write.** Each format has a verification gate that compares the output
  with the original plus the edits the batch declared. The output must open, be well-formed and
  consistent, and change nothing outside the declared scope; otherwise it is rejected.
- **A viewer reader for xlsx.** [`xlsx::view`](src/xlsx/view/mod.rs) streams a worksheet with
  `quick-xml` into a sparse cell store: values (cached results for formulas), formulas with
  shared groups expanded, style ids, merges, column widths and row heights, hidden rows and
  columns, frozen panes.
- **Tiles for canvas viewers.** [`xlsx::tile_codec`](src/xlsx/tile_codec.rs) encodes a window
  of a sheet as a small, versioned little-endian binary: display text, a style table already
  resolved to RGBA, merges and sizes. The format is specified in the module docs.
- **Excel styles and number formats.** [`xlsx::style_table`](src/xlsx/style_table/mod.rs)
  resolves `cellXfs` (fonts, fills, borders, alignment, theme colours with tint);
  [`numfmt`](src/numfmt/mod.rs) renders Excel number formats, dates and times, with `en-US` and
  `vi-VN` conventions; [`xlsx::cond_format`](src/xlsx/cond_format.rs) evaluates basic
  conditional formats.
- **Text layout and display lists.** [`text`](src/text/mod.rs) lays out paragraphs for cells,
  pages and slides (shaping, line breaking that handles Vietnamese stacked diacritics, font
  fallback); [`display`](src/display/mod.rs) turns a page into a list of rectangles, paths,
  glyph runs, images, clips and transforms, drawn to PNG with `tiny-skia`, sent to a canvas
  as the versioned binary format `AMBD`, or written as PDF with real, copyable text in
  embedded font subsets. See the [roadmap](#roadmap).

## Why another office crate

The Rust ecosystem already has good office crates. Each solves a different problem:

| Crate | What it does well | What it is not built for |
|---|---|---|---|
| [`calamine`](https://crates.io/crates/calamine) | Fast reading of xlsx, xls, xlsb and ods values and formulas | Writing; it is a reader |
| [`rust_xlsxwriter`](https://crates.io/crates/rust_xlsxwriter) | Writing new xlsx files with rich formatting, charts and tables | Opening or modifying an existing file |
| [`umya-spreadsheet`](https://crates.io/crates/umya-spreadsheet) | Reading, modifying and writing xlsx through a full in-memory object model | Guaranteeing that parts outside its model survive a round trip byte for byte |

`amba-office` targets the gap between them: change a few cells, rows, paragraphs or slides of a
file someone else made, and prove that nothing else changed. It is also built for viewers that
must look like Excel (resolved styles, number formats, locale) rather than for bulk data
extraction, where `calamine` remains the better tool. The comparison reflects our reading of
those projects' documentation; corrections are welcome.

## Quick start

```toml
[dependencies]
amba-office = "0.1"
serde_json = "1" # op batches are JSON values
```

[docs/INTEGRATING.md](docs/INTEGRATING.md) explains the edit → gate → save model, errors,
limits, features and stability. Four runnable examples go with it:
[`edit_xlsx`](examples/edit_xlsx.rs) (set cells and a formula, gate, save, read back),
[`docx_tracked_edit`](examples/docx_tracked_edit.rs) (a tracked paragraph insert),
[`to_pdf`](examples/to_pdf.rs) (docx or pptx to PDF) and
[`legacy_roundtrip`](examples/legacy_roundtrip.rs) (edit an `.xls` or `.doc` and save it back
as binary). Run one from a checkout with `cargo run --example edit_xlsx`. Without the bundled fonts
(about 7 MB), use `amba-office = { version = "0.1", default-features = false }`.

### Format a number the way Excel shows it

```rust
use amba_office::numfmt::{format, FormatOptions, Locale, Value};

let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
assert_eq!(format(Value::Number(1234.5), "#,##0.00", &vi).text, "1.234,50");
assert_eq!(format(Value::Number(46000.0), "dd/mm/yyyy", &vi).text, "09/12/2025");
```

### Read a window of a sheet with its styles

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

### Encode a tile for a canvas viewer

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

### Activity port v1

`amba_office::activity::event::ActivityEvent` is the wire shape a host emits when something writes
(or is about to write) an office file: `{ v: 1, source: { kind, id, label? }, file: { relPath, projectId?,
kind, version? }, phase: intent | applied | external_change, seq, at, targets, revisionId? }`, camelCase.
Types only, no IO. The JSON Schema is `schema/activity-event.v1.json`; a test keeps it in step with
the types. A new optional field stays v1; changing or removing a field is v2. `source.id` is opaque
and `source.label` is display text only: never use either for a permission check.

### Edit cells in place and verify the result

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

These examples are compiled as doc tests (`cargo test -p amba-office --doc`); the number-format
one also runs. Writing the file atomically, keeping revisions and locking are left to the host
application.

## Feature matrix

### Stability

| Label | Meaning | Areas |
|---|---|---|
| **stable** | Use it on real files; changes follow the semver policy | xlsx read, streaming view, number formats, styles and tiles; gated in-place edits of xlsx, docx and pptx |
| **preview** | Works on common files, known gaps listed in the CHANGELOG; the API may still move | legacy `.xls` and `.doc` (read, edit, save), PDF output |
| **experimental** | Works on the test set; expect gaps and API changes | legacy `.ppt`, `.xlsb` (read, edit, save), `.ods` (read only); recalculation, docx/pptx page layout and rendering |

Not supported: CSV import or export, flat XML `fods`, creating new encryption (password-protected
`.xls`, `.doc` and `.ppt` are read and re-encrypted on save, never newly encrypted).

### Rows

✅ works and is tested · 🚧 partial or in progress · ❌ not yet

The **Tests** column links the unit tests that cover each row (run them with
`cargo test -p amba-office`) and the runnable example where there is one
(`cargo run -p amba-office --example <name>`).

### xlsx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: cells, ranges, formats, rows/columns with reference shifting, sheets, merges, conditional formats, validation, defined names, tables, charts | ✅ | [`xlsx`](src/xlsx/mod.rs), [`xlsx::ops`](src/xlsx/ops.rs), [`edit`](src/edit.rs) | [`tests.rs`](src/xlsx/tests.rs), [`tests_structure.rs`](src/xlsx/tests_structure.rs), [`tests_set_range.rs`](src/xlsx/tests_set_range.rs), [`tests_append.rs`](src/xlsx/tests_append.rs), [`op_table_v2_tests.rs`](src/xlsx/op_table_v2_tests.rs) |
| Verification gate (untouched parts byte-identical, semantic diff vs declared scope) | ✅ | [`gate`](src/gate.rs) | [`tests.rs`](src/xlsx/tests.rs), [`tests_shared_unicode.rs`](src/xlsx/tests_shared_unicode.rs); example [`edit_with_gate`](examples/edit_with_gate.rs) |
| Recalculation of cached values (common functions) | 🚧 | [`xlsx::recalc`](src/xlsx/recalc.rs), [`evaluator`](src/evaluator.rs) | [`recalc.rs`](src/xlsx/recalc.rs), [`evaluator_tests.rs`](src/evaluator_tests.rs), [`evaluator_functions.rs`](src/evaluator_functions.rs), [`evaluator_criteria.rs`](src/evaluator_criteria.rs), [`evaluator_dates.rs`](src/evaluator_dates.rs), [`evaluator_arrays.rs`](src/evaluator_arrays.rs) |
| Excel row heights (font metrics for Calibri/Cambria up to 22 pt, Excel's table above) and wrapped-text lines measured with the bundled fonts | ✅ | [`xlsx::view`](src/xlsx/view/autosize.rs) | [`tests_autosize.rs`](src/xlsx/view/tests_autosize.rs), [`autosize.rs`](src/xlsx/view/autosize.rs) |
| Typed values reader (numbers, text, booleans, errors, dates by number format, 1904 system, formula text, uncached formulas marked or evaluated) | ✅ | [`xlsx::read`](src/xlsx/read/mod.rs) | [`tests.rs`](src/xlsx/read/tests.rs); calamine diff [`xlsx_diff`](examples/xlsx_diff.rs) |
| Streaming view reader (values, formulas, shared formulas on characters, layout, frozen panes) | ✅ | [`xlsx::view`](src/xlsx/view/mod.rs) | [`tests.rs`](src/xlsx/view/tests.rs), [`tests_hit.rs`](src/xlsx/view/tests_hit.rs), [`xml.rs`](src/xlsx/view/xml.rs), [`fidelity.rs`](src/xlsx/view/fidelity.rs); example [`read_workbook`](examples/read_workbook.rs) |
| Printing sheets to PDF: page setup (paper, orientation, scale, fit to pages, margins, breaks, print area, print titles, header/footer), cells, borders and charts painted into display lists | ✅ | [`xlsx::print`](src/xlsx/print/mod.rs) | [`tests.rs`](src/xlsx/print/tests.rs), [`header.rs`](src/xlsx/print/header.rs) |
| Writing a sheet's page setup (`set_page_setup`, owner only: `pageSetup`, `pageMargins`, `printOptions`, `pageSetUpPr fitToPage`, `_xlnm.Print_Area`, `_xlnm.Print_Titles`) and painting one page of a job (`workbook_page`, `workbook_plans`) | ✅ | [`xlsx::page_setup`](src/xlsx/page_setup.rs), [`xlsx::print`](src/xlsx/print/mod.rs) | [`tests.rs`](src/xlsx/print/tests.rs) |
| Resolved styles (fonts, fills, borders, alignment, theme + tint, indexed palette) | ✅ | [`xlsx::style_table`](src/xlsx/style_table/mod.rs), [`color`](src/color.rs) | [`tests.rs`](src/xlsx/style_table/tests.rs), [`color.rs`](src/color.rs) |
| Number formats (sections, conditions, colours, dates/times, fractions, 1900/1904, en-US and vi-VN) | ✅ | [`numfmt`](src/numfmt/mod.rs) | [`tests.rs`](src/numfmt/tests.rs), [`parse.rs`](src/numfmt/parse.rs), [`decimal.rs`](src/numfmt/decimal.rs); example [`number_format_vi`](examples/number_format_vi.rs) |
| Conditional formats: `cellIs`, simple `expression` | ✅ | [`xlsx::cond_format`](src/xlsx/cond_format.rs) | [`cond_format_tests.rs`](src/xlsx/cond_format_tests.rs) |
| Conditional formats: colour scales, data bars, icon sets, `x14` rules | ❌ | parsed and marked unsupported | [`cond_format_tests.rs`](src/xlsx/cond_format_tests.rs) (marked unsupported) |
| Binary tiles (format v1) | ✅ | [`xlsx::tile_codec`](src/xlsx/tile_codec.rs) | [`tile_codec_tests.rs`](src/xlsx/tile_codec_tests.rs); example [`render_tile`](examples/render_tile.rs) |
| Legacy `xls` (BIFF8) converted to an in-memory xlsx: values, formats, styles, layout, merges, names, formulas decoded from their tokens | ✅ | [`xls`](src/xls/mod.rs) | [`tests.rs`](src/xls/tests.rs), [`tests_formula.rs`](src/xls/tests_formula.rs); example [`xls_diff`](examples/xls_diff.rs) |
| OpenDocument `ods` converted to an in-memory xlsx: values, data-style number formats, styles, layout, merges, named ranges, freeze panes, OpenFormula translated to A1 (the rest kept as cached values and reported) | ✅ | [`ods`](src/ods/mod.rs) | [`tests.rs`](src/ods/tests.rs); example [`ods_diff`](examples/ods_diff.rs) |
| Legacy `xls` saved back as BIFF8 behind a gate (cells, formats, structure, charts, shapes, pictures, pivots); password-protected files read and re-encrypted (preview) | ✅ | [`xls`](src/xls/mod.rs), [`gate_bin`](src/gate_bin.rs) | [`tests.rs`](src/xls/tests.rs), [`tests_pivots.rs`](src/xls/tests_pivots.rs) |
| `xlsb` converted to an in-memory xlsx and saved back (experimental) | 🚧 | [`xlsb`](src/xlsb/mod.rs) | [`tests.rs`](src/xlsb/tests.rs), [`tests_structure.rs`](src/xlsb/tests_structure.rs), [`tests_objects.rs`](src/xlsb/tests_objects.rs) |
| Flat XML `fods`; writing `.ods` | ❌ | not read; `.ods` is a read format | — |

### docx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: text replace keeping run formatting, blocks, sections, styles, tables, headers/footers, fields | ✅ | [`docx`](src/docx/mod.rs), [`edit_docx`](src/edit_docx.rs) | [`tests.rs`](src/docx/tests.rs), [`tests_build.rs`](src/docx/tests_build.rs), [`tests_template.rs`](src/docx/tests_template.rs) |
| Layout ops: page size, orientation and margins per section; paragraph and run formatting of existing content (table cells included, field codes untouched); page breaks | ✅ | [`page`](src/docx/page.rs), [`format`](src/docx/format.rs) | [`tests_layout_ops.rs`](src/docx/tests_layout_ops.rs) |
| Tracked changes (edits as revisions, checked against "accept all") | ✅ | [`docx`](src/docx/mod.rs), [`gate_docx`](src/gate_docx.rs) | [`tests_tracked.rs`](src/docx/tests_tracked.rs) |
| Verification gate | ✅ | [`gate_docx`](src/gate_docx.rs) | [`tests.rs`](src/docx/tests.rs), [`tests_tracked.rs`](src/docx/tests_tracked.rs) |
| Layout estimates (text fit per block) | 🚧 | [`layout`](src/layout/mod.rs) | [`tests.rs`](src/layout/tests.rs) |
| Markdown (CommonMark + GFM tables, task lists, strikethrough) and plain text → `.docx`, pages and PDF on the Word layout (A4, page-number footer, pictures through a caller loader; links clickable and headings as bookmarks in the PDF) | ✅ | [`markdown`](src/markdown/mod.rs) | [`tests.rs`](src/markdown/tests.rs) |
| Page layout to display lists, PNG and PDF (experimental: page counts match Word on most files, line-exact pages do not yet) | 🚧 | [`docx_layout`](src/docx_layout/mod.rs) | [`tests`](src/docx_layout/tests) |
| Legacy `.doc` (Word 97-2003): read, typing in paragraphs and tables, fields, comments, revisions and notes, saved behind a gate (preview) | ✅ | [`doc`](src/doc/mod.rs) | [`save`](src/doc/save) tests |

### pptx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: text, notes, slides (add, duplicate, delete, move), tables, pictures | ✅ | [`pptx`](src/pptx/mod.rs), [`edit_pptx`](src/edit_pptx.rs) | [`tests.rs`](src/pptx/tests.rs), [`tests_slides.rs`](src/pptx/tests_slides.rs), [`table.rs`](src/pptx/table.rs), [`text.rs`](src/pptx/text.rs) |
| Native charts with their embedded workbooks, data labels | ✅ | [`pptx`](src/pptx/mod.rs) | [`tests_chart.rs`](src/pptx/tests_chart.rs), [`chart.rs`](src/pptx/chart.rs), [`chart_labels.rs`](src/pptx/chart_labels.rs) |
| Verification gate | ✅ | [`gate_pptx`](src/gate_pptx.rs) | [`tests.rs`](src/pptx/tests.rs), [`tests_slides.rs`](src/pptx/tests_slides.rs), [`tests_chart.rs`](src/pptx/tests_chart.rs) |
| Layout estimates (text fit per shape) | 🚧 | [`layout`](src/layout/mod.rs) | [`tests.rs`](src/layout/tests.rs) |
| Slide layout to display lists (masters, theme, geometry, fills, groups, tables, charts, pictures; experimental) | 🚧 | [`pptx_layout`](src/pptx_layout/mod.rs) | [`tests`](src/pptx_layout/tests) |
| Legacy `.ppt` (PowerPoint 97-2003): read, edit and save behind a gate (experimental) | 🚧 | [`ppt`](src/ppt/mod.rs) | [`tests.rs`](src/ppt/tests.rs) |

### Shared

| Feature | Status | Where | Tests |
|---|---|---|---|
| OPC part store (raw copy of untouched parts) | ✅ | [`opc`](src/opc.rs) | [`opc.rs`](src/opc.rs) |
| A1 references within Excel's grid limits | ✅ | [`a1`](src/a1.rs) | indirectly, through the xlsx and view tests; no direct tests yet |
| Text layout engine (shaping, line breaking, fallback) | ✅ | [`text`](src/text/mod.rs) | [`breaking.rs`](src/text/tests/breaking.rs), [`tabs.rs`](src/text/tests/tabs.rs), [`hit.rs`](src/text/tests/hit.rs), [`render.rs`](src/text/tests/render.rs); example [`text_layout`](examples/text_layout.rs) |
| Metric-compatible fonts: Carlito (Calibri), Caladea (Cambria), Liberation Sans, Serif and Mono (Arial, Times New Roman, Courier New), real bold and italic; feature `bundled-fonts`, on by default | ✅ | [`fonts`](src/fonts.rs), [`fonts/`](fonts/README.md) | [`fonts.rs`](src/text/tests/fonts.rs), [`tests_autosize.rs`](src/xlsx/view/tests_autosize.rs) |
| Display list → PNG (`tiny-skia`) and binary `AMBD` v1 for canvas | ✅ | [`display`](src/display/mod.rs) | [`raster.rs`](src/display/tests/raster.rs), [`codec.rs`](src/display/tests/codec.rs), [`parity.rs`](src/display/tests/parity.rs); example [`display_list`](examples/display_list.rs) |
| Display list → PDF (paths, clips, transforms, opacity groups, PNG images and JPEG kept as DCT, text in embedded TrueType subsets with ToUnicode, link annotations, outline/bookmarks, Flate-compressed streams) | ✅ | [`display::pdf`](src/display/pdf/mod.rs) | [`pdf.rs`](src/display/tests/pdf.rs), [`fonts.rs`](src/display/pdf/fonts.rs); example [`display_pdf`](examples/display_pdf.rs) |

## Limits

Every path that opens a zip package (xlsx, xlsm, xlsb, docx, pptx, ods) checks it against
[`zip_limits::Limits`](src/zip_limits.rs) before and while it inflates parts: at most
10,000 entries, 256 MB per entry and 1 GB in all (uncompressed), and at most 200:1
compression for any entry larger than 1 MB. Sizes are counted as bytes are read, so a
header that understates a size does not help. A package over a limit fails with an error
that starts with `package_too_large`. Entries stored without compression are not capped:
they cannot be larger than the input. Lower the limits for untrusted input:

```rust,no_run
use amba_office::docx::Document;
use amba_office::zip_limits::Limits;

let limits = Limits::default()
    .with_max_part_bytes(32 << 20)
    .with_max_total_bytes(128 << 20);
let doc = Document::open_with_limits(std::fs::read("in.docx").unwrap(), &limits);
```

`Workbook`, `Deck`, `Parts` and `verifier::package::Package` have `open_with_limits` too, and
`ViewWorkbook` has `from_bytes_with_limits`; `open` and `from_bytes` use the defaults.

## Roadmap

- **0.1**: standalone repository and first crates.io release; the stable areas above; docs,
  examples, CI on Linux, macOS and Windows.
- **0.2**: a smaller public surface (internal stages private, `#[non_exhaustive]` enums, typed
  errors), a JSON schema for the edit ops, size limits the caller can set for zip packages,
  and dependency upgrades (calamine, quick-xml, lopdf, zip).
- **Later**: `.xls` and `.doc` to stable; docx and pptx layout fidelity; more fuzz targets;
  possibly a split into format crates.

Versioning and the supported Rust version are described in [docs/POLICY.md](docs/POLICY.md),
the design in [ARCHITECTURE.md](ARCHITECTURE.md), and changes in [CHANGELOG.md](CHANGELOG.md).

## Contributing

Bug reports with a small, synthetic file are the most useful contribution. Never attach real
documents from customers or employers. See [CONTRIBUTING.md](CONTRIBUTING.md) (setup, tests,
fixture rules, DCO sign-off), the [Code of Conduct](CODE_OF_CONDUCT.md), and
[SECURITY.md](SECURITY.md) for reporting vulnerabilities privately.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

The fonts the crate bundles keep their own licences: Noto Sans and Fira Mono (SIL OFL 1.1),
and with the default feature `bundled-fonts` Carlito, Caladea and Liberation Sans, Serif and
Mono (SIL OFL 1.1, shipped unmodified; see [fonts/README.md](fonts/README.md) for the
Reserved Font Names and the Caladea notice). Build with `default-features = false` to leave
them out.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
