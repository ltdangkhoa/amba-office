# Feature matrix

Every feature with its status, the module that implements it and the tests that cover it.
The overview is in the [README](../README.md).

**Contents:** [At a glance](#at-a-glance) · [Formats](#formats) · [Where it fits](#where-it-fits) ·
[Stability](#stability) · [xlsx](#xlsx) · [docx](#docx) · [pptx](#pptx) · [Shared](#shared) ·
[Activity port v1](#activity-port-v1) · [Roadmap](#roadmap)

## At a glance

```mermaid
flowchart LR
    subgraph IN[Files]
        direction TB
        X[xlsx · xlsm]
        D[docx]
        P[pptx]
        L[xls · doc · ppt<br/>xlsb · ods]
    end

    subgraph CORE[amba-office]
        direction TB
        E[✏️ Edit<br/>op batch → bytes]
        G[🛡️ Gate<br/>verify vs scope]
        V[👁️ View<br/>stream · style · format]
        R[🖨️ Render<br/>text · pages · slides]
    end

    subgraph OUT[Outputs]
        direction TB
        S[💾 same format, saved]
        T[🧩 tiles for a canvas grid]
        PNG[🖼️ PNG]
        AM[🎨 AMBD display list]
        PDF[📄 PDF with real text]
    end

    IN --> E --> G --> S
    IN --> V --> T
    IN --> R --> PNG & AM & PDF
```

## Formats

| Format | Read | Edit + gate | Save back | Render | Stability |
|---|:-:|:-:|:-:|:-:|---|
| **xlsx** · xlsm | ✅ | ✅ | ✅ | ✅ print to PDF | stable · PDF preview |
| **docx** | ✅ | ✅ tracked or not | ✅ | 🚧 pages | stable · layout experimental |
| **pptx** | ✅ | ✅ incl. charts | ✅ | 🚧 slides | stable · layout experimental |
| xls (BIFF8) | ✅ | ✅ | ✅ as xls | via xlsx | preview |
| doc (Word 97) | ✅ | ✅ | ✅ as doc | via docx | preview |
| ppt | ✅ | 🚧 | 🚧 as ppt | via pptx | experimental |
| xlsb | ✅ | 🚧 | 🚧 as xlsb | via xlsx | experimental |
| ods | ✅ | 🚧 | 🚧 as ods | via xlsx | experimental |
| csv · tsv | ✅ | ✅ | ✅ as csv | via xlsx | preview |
| Markdown · text | ✅ | — | → docx | ✅ PDF | preview |

✅ works and is tested · 🚧 partial · — not supported.
Every row, with the module and the tests behind it: the sections below.

## Where it fits

| Crate | Best at | Not built for |
|---|---|---|
| [`calamine`](https://crates.io/crates/calamine) | fast reading of values and formulas | writing |
| [`rust_xlsxwriter`](https://crates.io/crates/rust_xlsxwriter) | writing new, richly formatted xlsx | changing an existing file |
| [`umya-spreadsheet`](https://crates.io/crates/umya-spreadsheet) | read, modify, write through a full object model | keeping parts outside its model byte for byte |
| **amba-office** | small, verified edits to existing xlsx/docx/pptx; viewers that look like Office | bulk data extraction (use `calamine`) |

This is our reading of those projects' docs; corrections are welcome.

## Stability

| Label | Meaning | Areas |
|---|---|---|
| **stable** | Use it on real files; changes follow the semver policy | xlsx read, streaming view, number formats, styles and tiles; gated in-place edits of xlsx, docx and pptx |
| **preview** | Works on common files, known gaps listed in the CHANGELOG; the API may still move | legacy `.xls` and `.doc` (read, edit, save), PDF output |
| **experimental** | Works on the test set; expect gaps and API changes | legacy `.ppt`, `.xlsb` and `.ods` (read, edit, save); recalculation, docx/pptx page layout and rendering |

Not supported: flat XML `fods`, creating new encryption (password-protected
`.xls`, `.doc` and `.ppt` are read and re-encrypted on save, never newly encrypted).

## Legend

✅ works and is tested · 🚧 partial or in progress · ❌ not yet

The **Tests** column links the unit tests that cover each row (run them with
`cargo test -p amba-office`) and the runnable example where there is one
(`cargo run -p amba-office --example <name>`).

## xlsx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: cells, ranges, formats, rows/columns with reference shifting, sheets, merges, conditional formats, validation, defined names, tables, charts | ✅ | [`xlsx`](../src/xlsx/mod.rs), [`xlsx::ops`](../src/xlsx/ops.rs), [`edit`](../src/edit.rs) | [`tests.rs`](../src/xlsx/tests.rs), [`tests_structure.rs`](../src/xlsx/tests_structure.rs), [`tests_set_range.rs`](../src/xlsx/tests_set_range.rs), [`tests_append.rs`](../src/xlsx/tests_append.rs), [`op_table_v2_tests.rs`](../src/xlsx/op_table_v2_tests.rs) |
| Verification gate (untouched parts byte-identical, semantic diff vs declared scope) | ✅ | [`gate`](../src/gate.rs) | [`tests.rs`](../src/xlsx/tests.rs), [`tests_shared_unicode.rs`](../src/xlsx/tests_shared_unicode.rs); example [`edit_with_gate`](../examples/edit_with_gate.rs) |
| Recalculation of cached values (common functions) | 🚧 | [`xlsx::recalc`](../src/xlsx/recalc.rs), [`evaluator`](../src/evaluator.rs) | [`recalc.rs`](../src/xlsx/recalc.rs), [`evaluator_tests.rs`](../src/evaluator_tests.rs), [`evaluator_functions.rs`](../src/evaluator_functions.rs), [`evaluator_criteria.rs`](../src/evaluator_criteria.rs), [`evaluator_dates.rs`](../src/evaluator_dates.rs), [`evaluator_arrays.rs`](../src/evaluator_arrays.rs) |
| Excel row heights (font metrics for Calibri/Cambria up to 22 pt, Excel's table above) and wrapped-text lines measured with the bundled fonts | ✅ | [`xlsx::view`](../src/xlsx/view/autosize.rs) | [`tests_autosize.rs`](../src/xlsx/view/tests_autosize.rs), [`autosize.rs`](../src/xlsx/view/autosize.rs) |
| Typed values reader (numbers, text, booleans, errors, dates by number format, 1904 system, formula text, uncached formulas marked or evaluated) | ✅ | [`xlsx::read`](../src/xlsx/read/mod.rs) | [`tests.rs`](../src/xlsx/read/tests.rs); calamine diff [`xlsx_diff`](../examples/xlsx_diff.rs) |
| Streaming view reader (values, formulas, shared formulas on characters, layout, frozen panes) | ✅ | [`xlsx::view`](../src/xlsx/view/mod.rs) | [`tests.rs`](../src/xlsx/view/tests.rs), [`tests_hit.rs`](../src/xlsx/view/tests_hit.rs), [`xml.rs`](../src/xlsx/view/xml.rs), [`fidelity.rs`](../src/xlsx/view/fidelity.rs); example [`read_workbook`](../examples/read_workbook.rs) |
| Printing sheets to PDF: page setup (paper, orientation, scale, fit to pages, margins, breaks, print area, print titles, header/footer), cells, borders and charts painted into display lists | ✅ | [`xlsx::print`](../src/xlsx/print/mod.rs) | [`tests.rs`](../src/xlsx/print/tests.rs), [`header.rs`](../src/xlsx/print/header.rs) |
| Writing a sheet's page setup (`set_page_setup`, owner only: `pageSetup`, `pageMargins`, `printOptions`, `pageSetUpPr fitToPage`, `_xlnm.Print_Area`, `_xlnm.Print_Titles`) and painting one page of a job (`workbook_page`, `workbook_plans`) | ✅ | [`xlsx::page_setup`](../src/xlsx/page_setup.rs), [`xlsx::print`](../src/xlsx/print/mod.rs) | [`tests.rs`](../src/xlsx/print/tests.rs) |
| Resolved styles (fonts, fills, borders, alignment, theme + tint, indexed palette) | ✅ | [`xlsx::style_table`](../src/xlsx/style_table/mod.rs), [`color`](../src/color.rs) | [`tests.rs`](../src/xlsx/style_table/tests.rs), [`color.rs`](../src/color.rs) |
| Number formats (sections, conditions, colours, dates/times, fractions, 1900/1904, en-US and vi-VN) | ✅ | [`numfmt`](../src/numfmt/mod.rs) | [`tests.rs`](../src/numfmt/tests.rs), [`parse.rs`](../src/numfmt/parse.rs), [`decimal.rs`](../src/numfmt/decimal.rs); example [`number_format_vi`](../examples/number_format_vi.rs) |
| Conditional formats: `cellIs`, simple `expression` | ✅ | [`xlsx::cond_format`](../src/xlsx/cond_format.rs) | [`cond_format_tests.rs`](../src/xlsx/cond_format_tests.rs) |
| Conditional formats: colour scales, data bars, icon sets, `x14` rules | ❌ | parsed and marked unsupported | [`cond_format_tests.rs`](../src/xlsx/cond_format_tests.rs) (marked unsupported) |
| Binary tiles (format v1) | ✅ | [`xlsx::tile_codec`](../src/xlsx/tile_codec.rs) | [`tile_codec_tests.rs`](../src/xlsx/tile_codec_tests.rs); example [`render_tile`](../examples/render_tile.rs) |
| Legacy `xls` (BIFF8) converted to an in-memory xlsx: values, formats, styles, layout, merges, names, formulas decoded from their tokens | ✅ | [`xls`](../src/xls/mod.rs) | [`tests.rs`](../src/xls/tests.rs), [`tests_formula.rs`](../src/xls/tests_formula.rs); example [`xls_diff`](../examples/xls_diff.rs) |
| OpenDocument `ods` converted to an in-memory xlsx: values, data-style number formats, styles, layout, merges, named ranges, freeze panes, OpenFormula translated to A1 (the rest kept as cached values and reported) | ✅ | [`ods`](../src/ods/mod.rs) | [`tests.rs`](../src/ods/tests.rs); example [`ods_diff`](../examples/ods_diff.rs) |
| Legacy `xls` saved back as BIFF8 behind a gate (cells, formats, structure, charts, shapes, pictures, pivots); password-protected files read and re-encrypted (preview) | ✅ | [`xls`](../src/xls/mod.rs), [`gate_bin`](../src/gate_bin.rs) | [`tests.rs`](../src/xls/tests.rs), [`tests_pivots.rs`](../src/xls/tests_pivots.rs) |
| `xlsb` converted to an in-memory xlsx and saved back (experimental) | 🚧 | [`xlsb`](../src/xlsb/mod.rs) | [`tests.rs`](../src/xlsb/tests.rs), [`tests_structure.rs`](../src/xlsb/tests_structure.rs), [`tests_objects.rs`](../src/xlsb/tests_objects.rs) |
| Flat XML `fods` | ❌ | not read | — |

## docx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: text replace keeping run formatting, blocks, sections, styles, tables, headers/footers, fields | ✅ | [`docx`](../src/docx/mod.rs), [`edit_docx`](../src/edit_docx.rs) | [`tests.rs`](../src/docx/tests.rs), [`tests_build.rs`](../src/docx/tests_build.rs), [`tests_template.rs`](../src/docx/tests_template.rs) |
| Layout ops: page size, orientation and margins per section; paragraph and run formatting of existing content (table cells included, field codes untouched); page breaks | ✅ | [`page`](../src/docx/page.rs), [`format`](../src/docx/format.rs) | [`tests_layout_ops.rs`](../src/docx/tests_layout_ops.rs) |
| Tracked changes (edits as revisions, checked against "accept all") | ✅ | [`docx`](../src/docx/mod.rs), [`gate_docx`](../src/gate_docx.rs) | [`tests_tracked.rs`](../src/docx/tests_tracked.rs) |
| Verification gate | ✅ | [`gate_docx`](../src/gate_docx.rs) | [`tests.rs`](../src/docx/tests.rs), [`tests_tracked.rs`](../src/docx/tests_tracked.rs) |
| Layout estimates (text fit per block) | 🚧 | [`layout`](../src/layout/mod.rs) | [`tests.rs`](../src/layout/tests.rs) |
| Markdown (CommonMark + GFM tables, task lists, strikethrough) and plain text → `.docx`, pages and PDF on the Word layout (A4, page-number footer, pictures through a caller loader; links clickable and headings as bookmarks in the PDF) | ✅ | [`markdown`](../src/markdown/mod.rs) | [`tests.rs`](../src/markdown/tests.rs) |
| Page layout to display lists, PNG and PDF (experimental: page counts match Word on most files, line-exact pages do not yet) | 🚧 | [`docx_layout`](../src/docx_layout/mod.rs) | [`tests`](../src/docx_layout/tests) |
| Legacy `.doc` (Word 97-2003): read, typing in paragraphs and tables, fields, comments, revisions and notes, saved behind a gate (preview) | ✅ | [`doc`](../src/doc/mod.rs) | [`save`](../src/doc/save) tests |

## pptx

| Feature | Status | Where | Tests |
|---|---|---|---|
| In-place edit ops: text, notes, slides (add, duplicate, delete, move), tables, pictures | ✅ | [`pptx`](../src/pptx/mod.rs), [`edit_pptx`](../src/edit_pptx.rs) | [`tests.rs`](../src/pptx/tests.rs), [`tests_slides.rs`](../src/pptx/tests_slides.rs), [`table.rs`](../src/pptx/table.rs), [`text.rs`](../src/pptx/text.rs) |
| Native charts with their embedded workbooks, data labels | ✅ | [`pptx`](../src/pptx/mod.rs) | [`tests_chart.rs`](../src/pptx/tests_chart.rs), [`chart.rs`](../src/pptx/chart.rs), [`chart_labels.rs`](../src/pptx/chart_labels.rs) |
| Verification gate | ✅ | [`gate_pptx`](../src/gate_pptx.rs) | [`tests.rs`](../src/pptx/tests.rs), [`tests_slides.rs`](../src/pptx/tests_slides.rs), [`tests_chart.rs`](../src/pptx/tests_chart.rs) |
| Layout estimates (text fit per shape) | 🚧 | [`layout`](../src/layout/mod.rs) | [`tests.rs`](../src/layout/tests.rs) |
| Slide layout to display lists (masters, theme, geometry, fills, groups, tables, charts, pictures; experimental) | 🚧 | [`pptx_layout`](../src/pptx_layout/mod.rs) | [`tests`](../src/pptx_layout/tests) |
| Legacy `.ppt` (PowerPoint 97-2003): read, edit and save behind a gate (experimental) | 🚧 | [`ppt`](../src/ppt/mod.rs) | [`tests.rs`](../src/ppt/tests.rs) |

## Shared

| Feature | Status | Where | Tests |
|---|---|---|---|
| OPC part store (raw copy of untouched parts) | ✅ | [`opc`](../src/opc.rs) | [`opc.rs`](../src/opc.rs) |
| A1 references within Excel's grid limits | ✅ | [`a1`](../src/a1.rs) | indirectly, through the xlsx and view tests; no direct tests yet |
| Text layout engine (shaping, line breaking, fallback) | ✅ | [`text`](../src/text/mod.rs) | [`breaking.rs`](../src/text/tests/breaking.rs), [`tabs.rs`](../src/text/tests/tabs.rs), [`hit.rs`](../src/text/tests/hit.rs), [`render.rs`](../src/text/tests/render.rs); example [`text_layout`](../examples/text_layout.rs) |
| Metric-compatible fonts: Carlito (Calibri), Caladea (Cambria), Liberation Sans, Serif and Mono (Arial, Times New Roman, Courier New), real bold and italic; feature `bundled-fonts`, on by default | ✅ | [`fonts`](../src/fonts.rs), [`fonts/`](../fonts/README.md) | [`fonts.rs`](../src/text/tests/fonts.rs), [`tests_autosize.rs`](../src/xlsx/view/tests_autosize.rs) |
| Display list → PNG (`tiny-skia`) and binary `AMBD` v1 for canvas | ✅ | [`display`](../src/display/mod.rs) | [`raster.rs`](../src/display/tests/raster.rs), [`codec.rs`](../src/display/tests/codec.rs), [`parity.rs`](../src/display/tests/parity.rs); example [`display_list`](../examples/display_list.rs) |
| Display list → PDF (paths, clips, transforms, opacity groups, PNG images and JPEG kept as DCT, text in embedded TrueType subsets with ToUnicode, link annotations, outline/bookmarks, Flate-compressed streams) | ✅ | [`display::pdf`](../src/display/pdf/mod.rs) | [`pdf.rs`](../src/display/tests/pdf.rs), [`fonts.rs`](../src/display/pdf/fonts.rs); example [`display_pdf`](../examples/display_pdf.rs) |

## Activity port v1

`amba_office::activity::event::ActivityEvent` is the wire shape a host emits when something writes
(or is about to write) an office file: `{ v: 1, source: { kind, id, label? }, file: { relPath, projectId?,
kind, version? }, phase: intent | applied | external_change, seq, at, targets, revisionId? }`, camelCase.
Types only, no IO. The JSON Schema is [`schema/activity-event.v1.json`](../schema/activity-event.v1.json); a test keeps it in step with
the types. A new optional field stays v1; changing or removing a field is v2. `source.id` is opaque
and `source.label` is display text only: never use either for a permission check.

## Roadmap

```mermaid
timeline
    0.1–0.5 : standalone repository, crates.io
            : typed errors, edit-op JSON schema
            : CI on Linux, macOS, Windows
    0.6 : page viewer (preview API, AMBD display lists)
        : amba-office-render, a TypeScript canvas viewer
    0.7 : read-only spreadsheet grid viewer
        : fast first tile, per-sheet caches, prefetch
        : charts, pictures and shapes on the grid
    0.8 : Excel's Insert / Delete Cells with shift
        : Excel parity of list validation
        : headless editing building blocks in amba-office-render
        : first npm releases of amba-office-render and amba-office-vue
    0.9 : large sheets: styled blanks, fast edit, find and filter
        : CSV, TSV and OpenDocument spreadsheets (.ods)
        : drawing hyperlinks
        : AutoFilter fixes
    Next : xls and doc to stable
         : ppt and xlsb edit and save
         : docx and pptx layout fidelity
```

Changes: [CHANGELOG.md](../CHANGELOG.md) · versioning and MSRV: [POLICY.md](POLICY.md).
