# Examples

Every file in [`examples/`](../examples), one line each. Run the commands from the crate's
directory (or add `-p amba-office` from a workspace). Arguments in `[brackets]` are optional;
examples marked *synthetic* build their input in memory and need no file.

![The web demo: a synthetic workbook in GridViewer](img/grid.png)

## Read

| I want to … | Example | Command |
|---|---|---|
| list sheets and read a window of cells with the text Excel shows (*synthetic*) | [`read_workbook.rs`](../examples/read_workbook.rs) | `cargo run --example read_workbook` |
| format numbers, dates and times as Excel does, in `vi-VN` and `en-US` | [`number_format_vi.rs`](../examples/number_format_vi.rs) | `cargo run --example number_format_vi` |
| get format, page count, a thumbnail or a PDF of any Office file, with timings | [`preview/`](../examples/preview/main.rs) | `cargo run --release --example preview -- FILE [--sheets] [--grid S] [--pdf OUT.pdf]` |
| time the preview calls on a synthetic set (docx, pptx, xlsx up to 100 MB) | [`preview/`](../examples/preview/main.rs) | `cargo run --release --example preview -- --bench` |

## Edit

| I want to … | Example | Command |
|---|---|---|
| set cells and a formula with an op batch, check with the gate, save (*synthetic* by default) | [`edit_xlsx.rs`](../examples/edit_xlsx.rs) | `cargo run --example edit_xlsx -- [IN.xlsx] [OUT.xlsx]` |
| see the verification gate accept an edit and reject an undeclared one (*synthetic*) | [`edit_with_gate.rs`](../examples/edit_with_gate.rs) | `cargo run --example edit_with_gate` |
| insert a paragraph into a Word file as a tracked change (*synthetic* by default) | [`docx_tracked_edit.rs`](../examples/docx_tracked_edit.rs) | `cargo run --example docx_tracked_edit -- [IN.docx] [OUT.docx] [AUTHOR]` |

## Render

| I want to … | Example | Command |
|---|---|---|
| see a workbook in a browser grid with sheet tabs, find and filter buttons (*synthetic*) | [`web-demo/`](../examples/web-demo/README.md) + [`web_demo_data.rs`](../examples/web_demo_data.rs) | `cargo run --example web_demo_data`, then `npm install && npm run dev` in `examples/web-demo` |
| put the editors into a Tauri app, with Vue and without | [`tauri-editor/`](../examples/tauri-editor/README.md) | `node pack.mjs && npm run build`, then `cargo run --manifest-path src-tauri/Cargo.toml` in `examples/tauri-editor` |
| encode a window of a sheet as an AMBT tile and decode it (*synthetic*) | [`render_tile.rs`](../examples/render_tile.rs) | `cargo run --example render_tile` |
| build a page as an AMBD display list and paint it to PNG (*synthetic*) | [`display_list.rs`](../examples/display_list.rs) | `cargo run --example display_list -- [OUT.png]` |
| lay out a Word file into pages and write a PDF plus one PNG per page | [`docx_pages.rs`](../examples/docx_pages.rs) | `cargo run --example docx_pages -- IN.docx [OUT_DIR] [SCALE]` |
| check how each chart of a deck is drawn and write those slides to PNG | [`slide_charts.rs`](../examples/slide_charts.rs) | `cargo run --example slide_charts -- DECK.pptx [OUT_DIR]` |
| write the grid fidelity corpus (layouts, tiles, expected text) | [`fidelity_corpus.rs`](../examples/fidelity_corpus.rs) | `cargo run --features test-support --example fidelity_corpus -- OUT_DIR` |
| write the grid inputs of a real spreadsheet for a side-by-side comparison | [`fidelity_xls.rs`](../examples/fidelity_xls.rs) | `cargo run --example fidelity_xls -- prepare FILE OUT_DIR PREFIX` |

## PDF

| I want to … | Example | Command |
|---|---|---|
| turn a Word file or a deck into a PDF with selectable text (*synthetic* by default) | [`to_pdf.rs`](../examples/to_pdf.rs) | `cargo run --example to_pdf -- [IN.docx\|IN.pptx] [OUT.pdf]` |
| write display lists (Vietnamese text, shapes, an image) as a PDF (*synthetic*) | [`display_pdf.rs`](../examples/display_pdf.rs) | `cargo run --example display_pdf -- [OUT.pdf]` |

<img src="img/pdf-page.png" alt="Page 1 of the to_pdf example's output" width="283">

## Diff

| I want to … | Example | Command |
|---|---|---|
| compare the xlsx values reader with calamine, cell by cell | [`xlsx_diff.rs`](../examples/xlsx_diff.rs) | `cargo run --example xlsx_diff -- [--show N] FILE_OR_DIR...` |
| compare the .xls converter with calamine's BIFF reader | [`xls_diff.rs`](../examples/xls_diff.rs) | `cargo run --example xls_diff -- [--show N] FILE_OR_DIR...` |
| compare the ODS converter with calamine's ODS reader | [`ods_diff.rs`](../examples/ods_diff.rs) | `cargo run --example ods_diff -- [--show N] FILE_OR_DIR...` |

## Legacy (.xls, .doc, .ppt, .xlsb)

| I want to … | Example | Command |
|---|---|---|
| change one thing in an `.xls` or `.doc` and save it in the same binary format | [`legacy_roundtrip.rs`](../examples/legacy_roundtrip.rs) | `cargo run --example legacy_roundtrip -- IN.xls\|IN.doc [OUT]` |
| read, no-op save and op save one binary file, one JSON line per phase | [`fidelity_bin.rs`](../examples/fidelity_bin.rs) | `cargo run --example fidelity_bin -- check FILE OUT_DIR` |
| lay out a Word file (`.doc` through its docx twin) and print its lines as JSON | [`doc_render.rs`](../examples/doc_render.rs) | `cargo run --example doc_render -- FILE OUT.pdf` |
| write a synthetic `.xls` and its re-containered copy (compound file round trip) | [`cfb_noop.rs`](../examples/cfb_noop.rs) | `cargo run --features test-support --example cfb_noop -- OUT_DIR` |

## Pivot

| I want to … | Example | Command |
|---|---|---|
| see what the crate reads and shows of a workbook's pivot tables | [`pivot_eval.rs`](../examples/pivot_eval.rs) | `cargo run --example pivot_eval -- FILE [LOCATIONS_JSON]` |
| create pivots on a synthetic book, then compare with another reader's copy | [`pivot_create.rs`](../examples/pivot_create.rs) | `cargo run --example pivot_create -- gen OUT_DIR` |

## Text

| I want to … | Example | Command |
|---|---|---|
| lay out paragraphs with the bundled fonts and paint them to PNG (*synthetic*) | [`text_layout.rs`](../examples/text_layout.rs) | `cargo run --example text_layout -- [OUT.png]` |
| print the text lines of each page of Word files as JSON | [`docx_lines.rs`](../examples/docx_lines.rs) | `cargo run --example docx_lines -- [--system-fonts] A.docx [B.docx ...]` |
| write the text calibration corpus (paragraphs per font, size and width) | [`text_calibration.rs`](../examples/text_calibration.rs) | `cargo run --example text_calibration -- OUT_DIR` |

## Screenshots

The images in [`img/`](img) come from the web demo and the `to_pdf` example, all on synthetic
data:

| Image | What it shows |
|---|---|
| [`grid.png`](img/grid.png) | `GridViewer`: number formats, merged title, an Excel table, a colour scale, a chart, sheet tabs |
| [`find.png`](img/find.png) | the find bar (`CellFindBar`) with its matches highlighted (`?find=Desk`) |
| [`autofilter.png`](img/autofilter.png) | the filter buttons and an open column popover (`AutoFilterLayer`, `?open=filter&col=1`) |
| [`pdf-page.png`](img/pdf-page.png) | page 1 of `to_pdf` output, rasterised |
