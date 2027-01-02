# Feature matrix

Every feature with its status, the module that implements it and the tests that cover it.
The overview is in the [README](../README.md).

**Contents:** [At a glance](#at-a-glance) · [Formats](#formats) · [Where it fits](#where-it-fits) ·
[Stability](#stability) · [xlsx](#xlsx) ·
[Other sheet formats](#other-sheet-formats) · [docx](#docx) · [pptx](#pptx) · [Shared](#shared) ·
[Activity port v1](#activity-port-v1) · [Roadmap](#roadmap)

## At a glance

```mermaid
flowchart LR
    subgraph IN[Files]
        direction TB
        X[xlsx · xlsm]
        D[docx]
        P[pptx]
        L[xls · doc · ppt<br/>xlsb · ods · csv]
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
| **xlsx** · xlsm ¹ | ✅ | ✅ | ✅ | ✅ print to PDF | stable · PDF preview |
| **docx** | ✅ | ✅ tracked or not | ✅ | 🚧 pages | stable · layout experimental |
| **pptx** | ✅ | ✅ incl. charts | ✅ | 🚧 slides | stable · layout experimental |
| xls (BIFF8) | ✅ | ✅ not every edit | ✅ as xls | via xlsx | preview |
| doc (Word 97) | ✅ | ✅ not every edit | ✅ as doc | via docx | preview |
| ppt | ✅ | 🚧 | 🚧 as ppt | via pptx | experimental |
| xlsb | ✅ | 🚧 | 🚧 as xlsb | via xlsx | experimental |
| ods | ✅ | 🚧 | 🚧 as ods | via xlsx | experimental |
| csv · tsv | ✅ encoding and delimiter found or chosen | ✅ byte splice, no gate | ✅ same encoding, or another | via xlsx | preview |
| Markdown · text | ✅ | — | → docx | ✅ PDF | preview |

✅ works and is tested · 🚧 partial · — not supported.

¹ An `.xlsm` is edited like an `.xlsx`, and its macro project is copied like every other part the
edit does not touch; no test opens one with macros yet.

An edit that a binary format or `ods` cannot carry is refused with a stable code and nothing is
written: [`tests_bin_truth.rs`](../src/tests_bin_truth.rs) (xls and xlsb, every op),
[`doc`](../src/doc/save/tests_truth.rs), [`ppt`](../src/ppt/tests_truth.rs), and examples for `ods` in
[`tests_save.rs`](../src/ods/tests_save.rs).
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
| **preview** | Works on common files, known gaps listed in the CHANGELOG; the API may still move | legacy `.xls` and `.doc` (read, edit, save), `.csv` and `.tsv`, PDF output |
| **experimental** | Works on the test set; expect gaps and API changes | legacy `.ppt`, `.xlsb` and `.ods` (read, edit, save); recalculation, docx/pptx page layout and rendering |

Not supported: flat XML `fods`, and setting, changing or removing a password (password-protected
files are read and saved with the same password).

## Legend

✅ works and is tested · 🚧 partial or in progress · ❌ not yet

The **Tests** column links the unit tests that cover each row (run them with
`cargo test -p amba-office`) and the runnable example where there is one
(`cargo run -p amba-office --example <name>`).

## xlsx

| Feature | Status | Where | Tests |
|---|---|---|---|
| Edits in place: cells, ranges, formats, rows and columns with their references, merges, widths and heights, defined names | ✅ | [`xlsx`](../src/xlsx/mod.rs), [`xlsx::ops`](../src/xlsx/ops.rs), [`edit`](../src/edit.rs) | [`tests.rs`](../src/xlsx/tests.rs), [`tests_structure.rs`](../src/xlsx/tests_structure.rs), [`tests_set_range.rs`](../src/xlsx/tests_set_range.rs), [`tests_append.rs`](../src/xlsx/tests_append.rs), [`axis_format_tests.rs`](../src/xlsx/axis_format_tests.rs), [`default_size_tests.rs`](../src/xlsx/default_size_tests.rs), [`format_tests.rs`](../src/xlsx/format_tests.rs) |
| Hide and show rows and columns; those shown again have the size they had, and a visible sum (`SUBTOTAL` with 101 to 111) follows | ✅ | [`xlsx::hide_lines`](../src/xlsx/hide_lines.rs) | [`hide_lines_tests.rs`](../src/xlsx/hide_lines_tests.rs), [`resize_tests.rs`](../crates/amba-office-session/src/resize_tests.rs) |
| Numbers stored as text: told in the tiles, turned into numbers, or ignored in the file (`<ignoredErrors>`) | ✅ | [`xlsx::ignored_errors`](../src/xlsx/ignored_errors.rs), [`plan_number_text`](../crates/amba-office-session/src/plan_number_text.rs) | [`ignored_errors_tests.rs`](../src/xlsx/ignored_errors_tests.rs), [`plan_number_text_tests.rs`](../crates/amba-office-session/src/plan_number_text_tests.rs) |
| Insert and delete cells with shift; tables, pictures, charts and threads move along | ✅ | [`xlsx::shift_cells`](../src/xlsx/shift_cells.rs) | [`shift_cells_tests.rs`](../src/xlsx/shift_cells_tests.rs), [`shift_cells_more_tests.rs`](../src/xlsx/shift_cells_more_tests.rs), [`shift_cells_table_tests.rs`](../src/xlsx/shift_cells_table_tests.rs) |
| Sheets: add, rename, copy, move, delete, hide, tab colour; references follow | ✅ | [`xlsx::sheet_tabs`](../src/xlsx/sheet_tabs.rs) | [`tests_sheet_tabs.rs`](../src/xlsx/tests_sheet_tabs.rs), [`tests_structure.rs`](../src/xlsx/tests_structure.rs) |
| Move a block with everything that refers to it; fill formulas and series | ✅ | [`xlsx::move_refs`](../src/xlsx/move_refs.rs), [`xlsx::fill_series`](../src/xlsx/fill_series.rs) | [`move_refs_tests.rs`](../src/xlsx/move_refs_tests.rs), [`move_objects_tests.rs`](../src/xlsx/move_objects_tests.rs), [`move_split_tests.rs`](../src/xlsx/move_split_tests.rs), [`move_spill_tests.rs`](../src/xlsx/move_spill_tests.rs), [`fill_series_tests.rs`](../src/xlsx/fill_series_tests.rs), [`fill.rs`](../src/xlsx/fill.rs) |
| Sort a range or a table, by one column or several, by values or by the colour of a fill or text | ✅ | [`xlsx::sort`](../src/xlsx/sort.rs) | [`sort_tests.rs`](../src/xlsx/sort_tests.rs), [`sort_objects_tests.rs`](../src/xlsx/sort_objects_tests.rs), [`table_sort_tests.rs`](../src/xlsx/table_sort_tests.rs) |
| AutoFilter: values, comparisons, parts of a text, between, by a cell, top and bottom, averages, date periods, years, months and days, colours, icons | ✅ | [`xlsx::auto_filter`](../src/xlsx/auto_filter.rs), [`xlsx::filter_criteria`](../src/xlsx/filter_criteria.rs) | [`auto_filter_tests.rs`](../src/xlsx/auto_filter_tests.rs), [`filter_criteria_tests.rs`](../src/xlsx/filter_criteria_tests.rs), [`filter_patch_tests.rs`](../src/xlsx/filter_patch_tests.rs), [`tests_filter_blanks.rs`](../src/xlsx/view/tests_filter_blanks.rs) |
| Find and replace in values and formulas | ✅ | [`xlsx::replace`](../src/xlsx/replace.rs), [`preview`](../src/preview/mod.rs) | [`replace_tests.rs`](../src/xlsx/replace_tests.rs), [`tests_find.rs`](../src/preview/tests_find.rs), [`tests_find_view.rs`](../src/preview/tests_find_view.rs), [`tests_find_both.rs`](../src/preview/tests_find_both.rs) |
| Freeze panes | ✅ | [`xlsx::freeze`](../src/xlsx/freeze.rs) | [`freeze_tests.rs`](../src/xlsx/freeze_tests.rs) |
| Tables: create, resize, rows and columns, header and totals rows, calculated columns, back to a range | ✅ | [`xlsx::tables`](../src/xlsx/tables.rs) | [`table_create_tests.rs`](../src/xlsx/table_create_tests.rs), [`table_resize_tests.rs`](../src/xlsx/table_resize_tests.rs), [`table_rows_tests.rs`](../src/xlsx/table_rows_tests.rs), [`table_cols_tests.rs`](../src/xlsx/table_cols_tests.rs), [`table_band_tests.rs`](../src/xlsx/table_band_tests.rs), [`table_header_tests.rs`](../src/xlsx/table_header_tests.rs), [`table_options_tests.rs`](../src/xlsx/table_options_tests.rs), [`table_calc_tests.rs`](../src/xlsx/table_calc_tests.rs), [`table_convert_tests.rs`](../src/xlsx/table_convert_tests.rs) |
| Pivot tables: create, edit fields, refresh, group dates; what it cannot refresh (calculated fields, for example) is refused with a reason | ✅ | [`xlsx::pivot`](../src/xlsx/pivot/mod.rs) | [`tests.rs`](../src/xlsx/pivot/tests.rs), [`tests_create.rs`](../src/xlsx/pivot/tests_create.rs), [`tests_edit.rs`](../src/xlsx/pivot/tests_edit.rs), [`tests_edit_groups.rs`](../src/xlsx/pivot/tests_edit_groups.rs), [`tests_group.rs`](../src/xlsx/pivot/tests_group.rs), [`tests_refusal.rs`](../src/xlsx/pivot/tests_refusal.rs); example [`pivot_create`](../examples/pivot_create.rs) |
| Charts: add from cells, in 15 types, change type, title, legend, axis titles and series ranges | ✅ | [`xlsx::chart_edit`](../src/xlsx/chart_edit.rs) | [`chart_edit_tests.rs`](../src/xlsx/chart_edit_tests.rs), [`chart_summary_tests.rs`](../src/xlsx/chart_summary_tests.rs), [`tests_chart_caches.rs`](../src/xlsx/tests_chart_caches.rs) |
| Pictures, shapes and charts on the sheet: move, resize, delete, link | ✅ | [`xlsx::drawing_edit`](../src/xlsx/drawing_edit.rs), [`xlsx::drawing_link_edit`](../src/xlsx/drawing_link_edit.rs) | [`drawing_edit.rs`](../src/xlsx/drawing_edit.rs), [`drawing_link_edit_tests.rs`](../src/xlsx/drawing_link_edit_tests.rs), [`tests_shape_links.rs`](../src/xlsx/view/tests_shape_links.rs) |
| Notes, threaded comments (reply, resolve, reopen) and hyperlinks | ✅ | [`xlsx::notes`](../src/xlsx/notes.rs), [`xlsx::threads`](../src/xlsx/threads.rs) | [`notes_tests.rs`](../src/xlsx/notes_tests.rs), [`threads_tests.rs`](../src/xlsx/threads_tests.rs) |
| Data validation: written by edits; lists read from text, ranges, names and formulas that find a range (`INDIRECT`, `OFFSET`, `INDEX`, `IF`, `CHOOSE`), `x14` lists included | ✅ | [`xlsx::view`](../src/xlsx/view/validation.rs) | [`tests_validation.rs`](../src/xlsx/view/tests_validation.rs), [`tests_list_source.rs`](../src/xlsx/view/tests_list_source.rs), [`tests_validation_contains.rs`](../src/xlsx/view/tests_validation_contains.rs), [`tests_validation_fmt.rs`](../src/xlsx/view/tests_validation_fmt.rs), [`tests_validation_x14.rs`](../src/xlsx/view/tests_validation_x14.rs), [`tests_structure_cfdv.rs`](../src/xlsx/tests_structure_cfdv.rs) |
| Data validation set and cleared for a range, and typed values checked against rules of every kind; formulas may read ranges, other sheets and names, and one that is not calculated lets the value through | ✅ | [`xlsx::dv_edit`](../src/xlsx/dv_edit.rs), [`xlsx::view`](../src/xlsx/view/validation.rs) | [`dv_edit_tests.rs`](../src/xlsx/dv_edit_tests.rs) |
| Defined names added, changed and deleted; everything in the file that uses a renamed one follows; the cells a name stands for | ✅ | [`xlsx::rename_name`](../src/xlsx/rename_name.rs), [`xlsx::names`](../src/xlsx/names.rs), [`xlsx::view`](../src/xlsx/view/named.rs) | [`rename_name_tests.rs`](../src/xlsx/rename_name_tests.rs), [`tests_names.rs`](../src/xlsx/tests_names.rs) |
| Conditional formats shown: cell values, formulas with the calculated functions, ranges, names and other sheets, texts, blanks, errors, time periods, top and bottom, averages, duplicates, colour scales, data bars, icon sets | ✅ | [`xlsx::cond_format`](../src/xlsx/cond_format.rs), [`xlsx::cf_graphics`](../src/xlsx/cf_graphics.rs) | [`cond_format_tests.rs`](../src/xlsx/cond_format_tests.rs), [`cf_graphics_tests.rs`](../src/xlsx/cf_graphics_tests.rs), [`rule_cells_tests.rs`](../src/xlsx/rule_cells_tests.rs), [`tests_outside.rs`](../src/xlsx/view/tests_outside.rs) |
| Conditional formats added, changed, deleted, reordered and cleared, of every kind that is shown | ✅ | [`xlsx::cf_edit`](../src/xlsx/cf_edit.rs), [`xlsx::objects`](../src/xlsx/objects.rs) | [`cf_edit_tests.rs`](../src/xlsx/cf_edit_tests.rs), [`tests.rs`](../src/xlsx/tests.rs), [`tests_structure_cfdv.rs`](../src/xlsx/tests_structure_cfdv.rs) |
| Conditional formats kept only in the `x14` extension: those that go by a formula, a value or a text are shown; icon sets of one's own choice are not. All stay in the file | ✅ | [`xlsx::view`](../src/xlsx/view/outside.rs) | [`tests_outside.rs`](../src/xlsx/view/tests_outside.rs) |
| Verification gate: untouched parts byte-identical, semantic diff against the declared scope | ✅ | [`gate`](../src/gate.rs) | [`gate_tests.rs`](../src/gate_tests.rs), [`gate_cells_tests.rs`](../src/gate_cells_tests.rs), [`gate_styles_tests.rs`](../src/gate_styles_tests.rs), [`gate_sizes_tests.rs`](../src/gate_sizes_tests.rs), [`gate_filter_tests.rs`](../src/gate_filter_tests.rs), [`tests_shared_unicode.rs`](../src/xlsx/tests_shared_unicode.rs); example [`edit_with_gate`](../examples/edit_with_gate.rs) |
| Fast edits of large sheets: cells, formats, sizes and filters spliced into the part, equal to the full engine | ✅ | [`xlsx::cell_patch`](../src/xlsx/cell_patch.rs), [`xlsx::style_patch`](../src/xlsx/style_patch.rs) | [`cell_patch_tests.rs`](../src/xlsx/cell_patch_tests.rs), [`style_patch_tests.rs`](../src/xlsx/style_patch_tests.rs), [`size_patch_tests.rs`](../src/xlsx/size_patch_tests.rs), [`filter_patch_tests.rs`](../src/xlsx/filter_patch_tests.rs) |
| Recalculation of cached values: about 240 functions, `TODAY` and `NOW` at the time the host gives (views show today's values, and opening a file never changes it), table references, spilling results, defined names that stand for fixed cells, a part of a table or one value. A formula with any other function or name is saved without a new value | 🚧 | [`xlsx::recalc`](../src/xlsx/recalc.rs), [`xlsx::names`](../src/xlsx/names.rs), [`evaluator`](../src/evaluator.rs), [`clock`](../src/clock.rs), [`xlsx::view::live`](../src/xlsx/view/live.rs) | [`recalc.rs`](../src/xlsx/recalc.rs), [`recalc_package_tests.rs`](../src/xlsx/recalc_package_tests.rs), [`recalc_xlookup_tests.rs`](../src/xlsx/recalc_xlookup_tests.rs), [`tests_structured_recalc.rs`](../src/xlsx/tests_structured_recalc.rs), [`tests_names.rs`](../src/xlsx/tests_names.rs), [`tests_time.rs`](../src/xlsx/tests_time.rs), [`tests_live.rs`](../src/xlsx/view/tests_live.rs), [`tests_subtotal_filter.rs`](../src/xlsx/tests_subtotal_filter.rs), [`spill_tests.rs`](../src/xlsx/spill_tests.rs), [`bool_tests.rs`](../src/xlsx/bool_tests.rs), [`evaluator_tests.rs`](../src/evaluator_tests.rs), [`evaluator_fn_tests.rs`](../src/evaluator_fn_tests.rs), [`evaluator_functions.rs`](../src/evaluator_functions.rs), [`evaluator_criteria_tests.rs`](../src/evaluator_criteria_tests.rs), [`evaluator_dates.rs`](../src/evaluator_dates.rs), [`evaluator_xlookup_tests.rs`](../src/evaluator_xlookup_tests.rs), [`evaluator_spill_tests.rs`](../src/evaluator_spill_tests.rs), [`evaluator_text_fns_tests.rs`](../src/evaluator_text_fns_tests.rs), [`evaluator_choice_tests.rs`](../src/evaluator_choice_tests.rs), [`evaluator_math_fns_tests.rs`](../src/evaluator_math_fns_tests.rs), [`evaluator_stats_tests.rs`](../src/evaluator_stats_tests.rs), [`evaluator_order_tests.rs`](../src/evaluator_order_tests.rs), [`evaluator_finance_tests.rs`](../src/evaluator_finance_tests.rs), [`evaluator_cash_tests.rs`](../src/evaluator_cash_tests.rs), [`evaluator_times_tests.rs`](../src/evaluator_times_tests.rs), [`evaluator_numbers_tests.rs`](../src/evaluator_numbers_tests.rs), [`evaluator_assets_tests.rs`](../src/evaluator_assets_tests.rs), [`evaluator_series_tests.rs`](../src/evaluator_series_tests.rs), [`evaluator_parts_tests.rs`](../src/evaluator_parts_tests.rs), [`evaluator_spill_shape_tests.rs`](../src/evaluator_spill_shape_tests.rs), [`evaluator_workdays_tests.rs`](../src/evaluator_workdays_tests.rs), [`evaluator_place_tests.rs`](../src/evaluator_place_tests.rs), [`evaluator_index_tests.rs`](../src/evaluator_index_tests.rs), [`recalc_large_tests.rs`](../src/xlsx/recalc_large_tests.rs) |
| Check of cached values against a recalculation | ✅ | [`xlsx::number_check`](../src/xlsx/number_check.rs) | [`number_check_tests.rs`](../src/xlsx/number_check_tests.rs) |
| Typed values reader (numbers, text, booleans, errors, dates by number format, 1904 system, formula text, uncached formulas marked or evaluated) | ✅ | [`xlsx::read`](../src/xlsx/read/mod.rs) | [`tests.rs`](../src/xlsx/read/tests.rs); calamine diff [`xlsx_diff`](../examples/xlsx_diff.rs) |
| Streaming view reader: values, formulas, layout, frozen panes; values computed for formulas without one; first rows before the whole sheet is read | ✅ | [`xlsx::view`](../src/xlsx/view/mod.rs) | [`tests.rs`](../src/xlsx/view/tests.rs), [`tests_hit.rs`](../src/xlsx/view/tests_hit.rs), [`xml.rs`](../src/xlsx/view/xml.rs), [`fidelity.rs`](../src/xlsx/view/fidelity.rs), [`tests_compute.rs`](../src/xlsx/view/tests_compute.rs), [`tests_grid_head.rs`](../src/preview/tests_grid_head.rs); example [`read_workbook`](../examples/read_workbook.rs) |
| Charts, pictures and shapes drawn over the cells | ✅ | [`xlsx::view`](../src/xlsx/view/mod.rs) | [`tests_charts.rs`](../src/xlsx/view/tests_charts.rs), [`tests_drawings.rs`](../src/xlsx/view/tests_drawings.rs), [`tests_shape_overflow.rs`](../src/xlsx/view/tests_shape_overflow.rs), [`tests_shape_shadow.rs`](../src/xlsx/view/tests_shape_shadow.rs), [`tests_drawing_clamp.rs`](../src/xlsx/view/tests_drawing_clamp.rs), [`tests_drawings.rs`](../src/preview/tests_drawings.rs) |
| Row heights as Excel sets them (font metrics for Calibri/Cambria up to 22 pt, Excel's table above) and wrapped-text lines measured with the bundled fonts, or with their advances kept as numbers in a build without them | ✅ | [`xlsx::view`](../src/xlsx/view/autosize.rs) | [`tests_autosize.rs`](../src/xlsx/view/tests_autosize.rs), [`autosize.rs`](../src/xlsx/view/autosize.rs) |
| Printing sheets to PDF: page setup (paper, orientation, scale, fit to pages, margins, breaks, print area, print titles, header/footer), cells, borders and charts painted into display lists. Pictures, conditional formats and rich text runs are not printed yet | ✅ | [`xlsx::print`](../src/xlsx/print/mod.rs) | [`tests.rs`](../src/xlsx/print/tests.rs), [`header.rs`](../src/xlsx/print/header.rs) |
| Writing a sheet's page setup (`set_page_setup`: `pageSetup`, `pageMargins`, `printOptions`, `pageSetUpPr fitToPage`, `_xlnm.Print_Area`, `_xlnm.Print_Titles`) and painting one page of a job (`workbook_page`, `workbook_plans`) | ✅ | [`xlsx::page_setup`](../src/xlsx/page_setup.rs), [`xlsx::print`](../src/xlsx/print/mod.rs) | [`tests.rs`](../src/xlsx/print/tests.rs) |
| Resolved styles (fonts, fills, borders, alignment, theme + tint, indexed palette) | ✅ | [`xlsx::style_table`](../src/xlsx/style_table/mod.rs), [`color`](../src/color.rs) | [`tests.rs`](../src/xlsx/style_table/tests.rs), [`tests.rs`](../src/xlsx/table_style/tests.rs), [`color.rs`](../src/color.rs) |
| Number formats (sections, conditions, colours, dates/times, fractions, 1900/1904, en-US and vi-VN) and reading typed numbers, dates and amounts | ✅ | [`numfmt`](../src/numfmt/mod.rs) | [`tests.rs`](../src/numfmt/tests.rs), [`parse.rs`](../src/numfmt/parse.rs), [`decimal.rs`](../src/numfmt/decimal.rs), [`currency.rs`](../src/numfmt/currency.rs), [`input.rs`](../src/numfmt/input.rs); example [`number_format_vi`](../examples/number_format_vi.rs) |
| Binary tiles for a canvas grid (`AMBT`) | ✅ | [`xlsx::tile_codec`](../src/xlsx/tile_codec.rs) | [`tile_codec_tests.rs`](../src/xlsx/tile_codec_tests.rs), [`tile_extras_tests.rs`](../src/xlsx/tile_extras_tests.rs); example [`render_tile`](../examples/render_tile.rs) |

## Other sheet formats

They are read into an in-memory xlsx, and saved back in their own format.

| Feature | Status | Where | Tests |
|---|---|---|---|
| `xls` (BIFF8) read: values, formats, styles, layout, merges, names, formulas, conditional formats, charts, pictures, shapes | ✅ | [`xls`](../src/xls/mod.rs) | [`tests.rs`](../src/xls/tests.rs), [`tests_formula.rs`](../src/xls/tests_formula.rs), [`tests_cond_formats.rs`](../src/xls/tests_cond_formats.rs), [`tests_charts.rs`](../src/xls/tests_charts.rs), [`tests_pictures.rs`](../src/xls/tests_pictures.rs), [`tests_shapes.rs`](../src/xls/tests_shapes.rs), [`tests_text_boxes.rs`](../src/xls/tests_text_boxes.rs); example [`xls_diff`](../examples/xls_diff.rs) |
| `xls` saved as BIFF8 behind a gate: cells, formats, sizes, freeze, merges, rows and columns, sheets, sort; pivots, charts and pictures follow. Refused with a code: copying or hiding a sheet, tab colours, defined names, page setup, appending rows, inserting and deleting cells with shift, tables, pivot edits, new or edited charts, notes, links, filters, conditional formats and data validation | ✅ | [`xls`](../src/xls/mod.rs), [`gate_bin`](../src/gate_bin.rs) | [`tests_save.rs`](../src/xls/tests_save.rs), [`tests_structure.rs`](../src/xls/tests_structure.rs), [`tests_structure_refs.rs`](../src/xls/tests_structure_refs.rs), [`tests_layout.rs`](../src/xls/tests_layout.rs), [`tests_ranges.rs`](../src/xls/tests_ranges.rs), [`tests_drawing_edit.rs`](../src/xls/tests_drawing_edit.rs), [`tests_recache.rs`](../src/xls/tests_recache.rs), [`tests_pivots.rs`](../src/xls/tests_pivots.rs), [`tests_bin_truth.rs`](../src/tests_bin_truth.rs) |
| `xlsb` read, and saved behind a gate: as `xls`, with notes, threads and links. Refused with a code: what `xls` refuses apart from those, sorting, and deleting a sheet that has notes, pictures, tables or links | 🚧 | [`xlsb`](../src/xlsb/mod.rs) | [`tests.rs`](../src/xlsb/tests.rs), [`tests_save.rs`](../src/xlsb/tests_save.rs), [`tests_structure.rs`](../src/xlsb/tests_structure.rs), [`tests_objects.rs`](../src/xlsb/tests_objects.rs), [`tests_notes.rs`](../src/xlsb/tests_notes.rs), [`tests_threads.rs`](../src/xlsb/tests_threads.rs), [`tests_links.rs`](../src/xlsb/tests_links.rs), [`tests_pivots.rs`](../src/xlsb/tests_pivots.rs), [`tests_bin_truth.rs`](../src/tests_bin_truth.rs) |
| `ods` read: values, number formats, styles, layout, merges, named ranges, freeze panes; formulas translated, the rest kept as saved values and reported | ✅ | [`ods`](../src/ods/mod.rs) | [`tests.rs`](../src/ods/tests.rs); example [`ods_diff`](../examples/ods_diff.rs) |
| `ods` saved behind a gate: cells, formats, rows and columns, sheets, layout; chart ranges follow. What it cannot carry is refused with a code | 🚧 | [`ods`](../src/ods/mod.rs) | [`tests_save.rs`](../src/ods/tests_save.rs), [`tests_save_scope.rs`](../src/ods/tests_save_scope.rs) |
| `csv` and `tsv`: read as UTF-8, or as UTF-16 when it has a byte order mark, and otherwise in the encoding the caller names (Windows-1258 or 1252, Shift_JIS, EUC-KR, GB18030); delimiter detected or chosen; shown and searched like a sheet; edits rewrite only their fields; saved in another encoding; converted to `xlsx` | ✅ | [`delimited`](../src/delimited/mod.rs) | [`tests.rs`](../src/delimited/tests.rs), [`tests_view.rs`](../src/delimited/tests_view.rs), [`tests_edit.rs`](../src/delimited/tests_edit.rs), [`tests_read.rs`](../src/delimited/tests_read.rs), [`tests_typed.rs`](../src/delimited/tests_typed.rs), [`fuzz_seeds.rs`](../tests/fuzz_seeds.rs) |
| Password-protected `xls`, `doc` and `ppt`: opened and saved with the same password (RC4 and XOR; no AES) | ✅ | [`offcrypto`](../src/offcrypto/mod.rs) | [`tests.rs`](../src/offcrypto/tests.rs) |
| Password-protected `xlsx`, `docx`, `pptx`, `xlsb`: opened with the password and saved with the same one; agile encryption (AES with SHA-1, SHA-256, SHA-384, SHA-512) and standard encryption (AES with SHA-1). Refused with a reason: other ciphers, files that open with a certificate only, agile files without a checksum | ✅ | [`encrypted`](../src/encrypted/mod.rs) | [`tests.rs`](../src/encrypted/tests.rs), [`tests.rs`](../src/preview/tests.rs) |
| Flat XML `fods` | ❌ | refused with an error | — |

## docx

| Feature | Status | Where | Tests |
|---|---|---|---|
| Edits in place: replace text keeping its formatting, blocks, sections, styles, tables, headers and footers, fields, templates | ✅ | [`docx`](../src/docx/mod.rs), [`edit_docx`](../src/edit_docx.rs) | [`tests.rs`](../src/docx/tests.rs), [`tests_build.rs`](../src/docx/tests_build.rs), [`tests_template.rs`](../src/docx/tests_template.rs) |
| Page size, orientation and margins per section; paragraph and run formatting of existing content (table cells included, field codes untouched); page breaks | ✅ | [`page`](../src/docx/page.rs), [`format`](../src/docx/format.rs) | [`tests_layout_ops.rs`](../src/docx/tests_layout_ops.rs), [`toc_tests.rs`](../src/docx/toc_tests.rs) |
| Typing for an editor: insert, delete, split and join paragraphs, paste, replace; beside fields, pictures and notes, in table cells, headers and text boxes | ✅ | [`docx::para_edit`](../src/docx/para_edit.rs) | [`para_edit_tests.rs`](../src/docx/para_edit_tests.rs), [`para_split_tests.rs`](../src/docx/para_split_tests.rs), [`para_delete_tests.rs`](../src/docx/para_delete_tests.rs), [`para_atoms_tests.rs`](../src/docx/para_atoms_tests.rs), [`para_pictures_tests.rs`](../src/docx/para_pictures_tests.rs), [`para_replace_tests.rs`](../src/docx/para_replace_tests.rs), [`para_texts_tests.rs`](../src/docx/para_texts_tests.rs), [`owner_paste_tests.rs`](../src/docx/owner_paste_tests.rs), [`target_tests.rs`](../src/docx/target_tests.rs) |
| Formatting and lists: runs, paragraphs, indents, built-in styles, bullets and numbering | ✅ | [`docx::owner_format`](../src/docx/owner_format.rs), [`docx::owner_list`](../src/docx/owner_list.rs) | [`owner_format_tests.rs`](../src/docx/owner_format_tests.rs), [`owner_indent_tests.rs`](../src/docx/owner_indent_tests.rs), [`owner_list_tests.rs`](../src/docx/owner_list_tests.rs), [`list_edit_tests.rs`](../src/docx/list_edit_tests.rs), [`builtin_styles_tests.rs`](../src/docx/builtin_styles_tests.rs) |
| Tables: insert, rows and columns through merges, sizes, fill from a copied range | ✅ | [`docx::owner_table`](../src/docx/owner_table.rs), [`docx::table_edit`](../src/docx/table_edit.rs) | [`owner_table_tests.rs`](../src/docx/owner_table_tests.rs), [`table_edit_tests.rs`](../src/docx/table_edit_tests.rs), [`table_size_tests.rs`](../src/docx/table_size_tests.rs), [`owner_table_fill_tests.rs`](../src/docx/owner_table_fill_tests.rs) |
| Insert pictures, headers and footers (first and even pages too), page numbers, footnotes and endnotes, a table of contents | ✅ | [`docx::owner_image`](../src/docx/owner_image.rs), [`docx::owner_hf`](../src/docx/owner_hf.rs), [`docx::toc`](../src/docx/toc.rs) | [`owner_image_tests.rs`](../src/docx/owner_image_tests.rs), [`owner_hf_tests.rs`](../src/docx/owner_hf_tests.rs), [`owner_hf_first_tests.rs`](../src/docx/owner_hf_first_tests.rs), [`owner_field_tests.rs`](../src/docx/owner_field_tests.rs), [`owner_note_tests.rs`](../src/docx/owner_note_tests.rs), [`owner_note_delete_tests.rs`](../src/docx/owner_note_delete_tests.rs), [`toc_tests.rs`](../src/docx/toc_tests.rs), [`toc_insert_tests.rs`](../src/docx/toc_insert_tests.rs) |
| Comments: add, reply, resolve, reopen, delete | ✅ | [`docx::owner_comment`](../src/docx/owner_comment.rs) | [`owner_comment_tests.rs`](../src/docx/owner_comment_tests.rs) |
| Tracked changes: edits written as revisions, checked against "accept all"; typing beside existing ones; accept and reject | ✅ | [`docx`](../src/docx/mod.rs), [`docx::review`](../src/docx/review.rs) | [`tests_tracked.rs`](../src/docx/tests_tracked.rs), [`para_tracked_tests.rs`](../src/docx/para_tracked_tests.rs), [`para_delete_tracked_tests.rs`](../src/docx/para_delete_tracked_tests.rs), [`review_tests.rs`](../src/docx/review_tests.rs), [`tests_author.rs`](../src/docx/tests_author.rs); example [`docx_tracked_edit`](../examples/docx_tracked_edit.rs) |
| What an edit changed, block by block, and undo of single changes | ✅ | [`docx::step_diff`](../src/docx/step_diff.rs), [`docx::step_undo`](../src/docx/step_undo.rs) | [`step_diff_tests.rs`](../src/docx/step_diff_tests.rs), [`step_undo_tests.rs`](../src/docx/step_undo_tests.rs) |
| Verification gate | ✅ | [`gate_docx`](../src/gate_docx.rs) | [`tests.rs`](../src/docx/tests.rs), [`tests_tracked.rs`](../src/docx/tests_tracked.rs), [`verify_gate.rs`](../src/docx_layout/tests/verify_gate.rs) |
| Layout estimates (text fit per block) | 🚧 | [`layout`](../src/layout/mod.rs) | [`tests.rs`](../src/layout/tests.rs) |
| Page layout to display lists, PNG and PDF: sections, columns, tables, notes, pictures and wrapped text, shapes, text boxes, revision marks. Experimental: page counts match on most test files, lines not yet on all | 🚧 | [`docx_layout`](../src/docx_layout/mod.rs) | [`flow.rs`](../src/docx_layout/tests/flow.rs), [`columns.rs`](../src/docx_layout/tests/columns.rs), [`fidelity.rs`](../src/docx_layout/tests/fidelity.rs), [`objects.rs`](../src/docx_layout/tests/objects.rs), [`cell_objects.rs`](../src/docx_layout/tests/cell_objects.rs), [`frames.rs`](../src/docx_layout/tests/frames.rs), [`shapes.rs`](../src/docx_layout/tests/shapes.rs), [`tracked.rs`](../src/docx_layout/tests/tracked.rs), [`links.rs`](../src/docx_layout/tests/links.rs), [`incremental.rs`](../src/docx_layout/tests/incremental.rs) |
| Lines and caret places of a page for an editor | 🚧 | [`docx_layout::lines`](../src/docx_layout/lines.rs) | [`lines.rs`](../src/docx_layout/tests/lines.rs), [`lines_exact.rs`](../src/docx_layout/tests/lines_exact.rs), [`lines_recorded.rs`](../src/docx_layout/tests/lines_recorded.rs), [`lines_codec.rs`](../src/docx_layout/tests/lines_codec.rs); example [`docx_lines`](../examples/docx_lines.rs) |
| Markdown (CommonMark + GFM tables, task lists, strikethrough) and plain text → `.docx`, pages and PDF on the Word layout (A4, page-number footer, pictures through a caller loader; links clickable and headings as bookmarks in the PDF) | ✅ | [`markdown`](../src/markdown/mod.rs) | [`tests.rs`](../src/markdown/tests.rs), [`pdf_nav.rs`](../src/display/tests/pdf_nav.rs) |
| `doc` (Word 97-2003) read: text, styles, lists, tables, fields, notes, comments, revisions, headers, pictures, shapes | ✅ | [`doc`](../src/doc/mod.rs) | [`tests.rs`](../src/doc/tests.rs), [`tests_stories.rs`](../src/doc/tests_stories.rs), [`tests_draw.rs`](../src/doc/tests_draw.rs), [`tests_render.rs`](../src/doc/tests_render.rs) |
| `doc` saved behind a gate: typing, formatting, lists, tables, headers and footers, text beside fields, notes, comments, tracked typing. Updating fields, new fields, page setup and section breaks are refused with a code | ✅ | [`doc::save`](../src/doc/save/mod.rs) | [`tests.rs`](../src/doc/save/tests.rs), [`tests_tables.rs`](../src/doc/save/tests_tables.rs), [`tests_fields.rs`](../src/doc/save/tests_fields.rs), [`tests_notes.rs`](../src/doc/save/tests_notes.rs), [`tests_comments.rs`](../src/doc/save/tests_comments.rs), [`tests_revisions.rs`](../src/doc/save/tests_revisions.rs), [`tests_pictures.rs`](../src/doc/save/tests_pictures.rs), [`tests_floats.rs`](../src/doc/save/tests_floats.rs), [`tests_layouts.rs`](../src/doc/save/tests_layouts.rs), [`tests_truth.rs`](../src/doc/save/tests_truth.rs) |

## pptx

| Feature | Status | Where | Tests |
|---|---|---|---|
| Edits in place: text, notes, slides (add from a layout, duplicate, delete, move), tables, pictures | ✅ | [`pptx`](../src/pptx/mod.rs), [`edit_pptx`](../src/edit_pptx.rs) | [`tests.rs`](../src/pptx/tests.rs), [`tests_slides.rs`](../src/pptx/tests_slides.rs), [`table.rs`](../src/pptx/table.rs), [`text.rs`](../src/pptx/text.rs) |
| Typing and formatting for an editor: characters, paragraphs, list levels, empty placeholders, new text boxes | ✅ | [`pptx::para_edit`](../src/pptx/para_edit.rs), [`pptx::format_edit`](../src/pptx/format_edit.rs) | [`para_edit_tests.rs`](../src/pptx/para_edit_tests.rs), [`format_edit_tests.rs`](../src/pptx/format_edit_tests.rs), [`level_edit_tests.rs`](../src/pptx/level_edit_tests.rs), [`new_text_tests.rs`](../src/pptx/new_text_tests.rs) |
| Shapes: move, resize, rotate, order, duplicate, cut and paste between slides; change the layout of a slide | ✅ | [`pptx::xfrm`](../src/pptx/xfrm.rs), [`pptx::layout`](../src/pptx/layout.rs) | [`tests_xfrm.rs`](../src/pptx/tests_xfrm.rs), [`tests_dup.rs`](../src/pptx/tests_dup.rs), [`tests_paste.rs`](../src/pptx/tests_paste.rs), [`tests_layout.rs`](../src/pptx/tests_layout.rs) |
| Table rows and columns, through merged cells | ✅ | [`pptx::table_grid`](../src/pptx/table_grid.rs) | [`table_grid_tests.rs`](../src/pptx/table_grid_tests.rs), [`tests_chart.rs`](../src/pptx/tests_chart.rs) |
| Native charts with their embedded workbooks, data labels | ✅ | [`pptx`](../src/pptx/mod.rs) | [`tests_chart.rs`](../src/pptx/tests_chart.rs), [`tests_chart_caches.rs`](../src/pptx/tests_chart_caches.rs), [`chart.rs`](../src/pptx/chart.rs), [`chart_labels.rs`](../src/pptx/chart_labels.rs) |
| What an edit changed, shape by shape, and undo of single changes | ✅ | [`pptx::step_diff`](../src/pptx/step_diff.rs), [`pptx::step_undo`](../src/pptx/step_undo.rs) | [`step_diff_tests.rs`](../src/pptx/step_diff_tests.rs), [`step_undo_tests.rs`](../src/pptx/step_undo_tests.rs) |
| Verification gate | ✅ | [`gate_pptx`](../src/gate_pptx.rs) | [`gate_tests.rs`](../src/gate_tests.rs), [`tests.rs`](../src/pptx/tests.rs), [`tests_slides.rs`](../src/pptx/tests_slides.rs), [`tests_chart.rs`](../src/pptx/tests_chart.rs) |
| Layout estimates (text fit per shape) | 🚧 | [`layout`](../src/layout/mod.rs) | [`tests.rs`](../src/layout/tests.rs) |
| Slides to display lists, PNG and PDF: masters, theme, geometry, fills, shadows, groups, tables, charts, pictures, stored SmartArt drawings; notes pages (experimental) | 🚧 | [`pptx_layout`](../src/pptx_layout/mod.rs) | [`inherit.rs`](../src/pptx_layout/tests/inherit.rs), [`colors.rs`](../src/pptx_layout/tests/colors.rs), [`shapes.rs`](../src/pptx_layout/tests/shapes.rs), [`presets.rs`](../src/pptx_layout/tests/presets.rs), [`text_body.rs`](../src/pptx_layout/tests/text_body.rs), [`tables.rs`](../src/pptx_layout/tests/tables.rs), [`native_charts.rs`](../src/pptx_layout/tests/native_charts.rs), [`smartart.rs`](../src/pptx_layout/tests/smartart.rs), [`effects.rs`](../src/pptx_layout/tests/effects.rs), [`pdf_export.rs`](../src/pptx_layout/tests/pdf_export.rs) |
| `ppt` (PowerPoint 97-2003) read: text, styles, notes, shapes, pictures, links, tables; damaged files repaired and reported (experimental) | 🚧 | [`ppt`](../src/ppt/mod.rs) | [`tests.rs`](../src/ppt/tests.rs), [`tests_repair.rs`](../src/ppt/tests_repair.rs) |
| `ppt` saved behind a gate: text and its formatting, notes, moving shapes, adding, moving and deleting slides. Deleting or reordering shapes, tables, charts, pictures and copies are refused with a code; a slide keeps its layout (experimental) | 🚧 | [`ppt`](../src/ppt/mod.rs) | [`tests_save.rs`](../src/ppt/tests_save.rs), [`tests_notes.rs`](../src/ppt/tests_notes.rs), [`tests_truth.rs`](../src/ppt/tests_truth.rs) |

## Shared

| Feature | Status | Where | Tests |
|---|---|---|---|
| New files: an empty workbook, document or deck | ✅ | [`new_file`](../src/new_file.rs) | [`new_file_tests.rs`](../src/new_file_tests.rs) |
| OPC part store (raw copy of untouched parts) | ✅ | [`opc`](../src/opc.rs) | [`opc.rs`](../src/opc.rs) |
| A1 references within the grid limits of xlsx | ✅ | [`a1`](../src/a1.rs) | indirectly, through the xlsx and view tests; no direct tests yet |
| Previews without a host: thumbnails, pages, sheets as tiles, find, document properties; limits, deadline and cancel on every call | ✅ | [`preview`](../src/preview/mod.rs) | [`tests.rs`](../src/preview/tests.rs), [`tests_page.rs`](../src/preview/tests_page.rs), [`tests_display.rs`](../src/preview/tests_display.rs), [`tests_grid.rs`](../src/preview/tests_grid.rs), [`tests_cancel.rs`](../src/preview/tests_cancel.rs), [`tests_broken.rs`](../src/preview/tests_broken.rs) |
| Charts drawn natively: columns, bars, lines, areas, pies, doughnuts, radar, scatter, bubble, stock, surface, combinations with a second axis, trendlines, error bars, log axes | ✅ | [`chart`](../src/chart/mod.rs) | [`draw.rs`](../src/chart/tests/draw.rs), [`parse.rs`](../src/chart/tests/parse.rs), [`scale.rs`](../src/chart/tests/scale.rs), [`radar.rs`](../src/chart/tests/radar.rs), [`stock.rs`](../src/chart/tests/stock.rs), [`surface.rs`](../src/chart/tests/surface.rs), [`xy.rs`](../src/chart/tests/xy.rs), [`trend.rs`](../src/chart/tests/trend.rs), [`log_axis.rs`](../src/chart/tests/log_axis.rs) |
| Charts of the newer `chartex` kind (waterfall, treemap, …) and scatter combined with columns | ❌ | a stored picture or a labelled box is drawn | [`parse.rs`](../src/chart/tests/parse.rs), [`xy.rs`](../src/chart/tests/xy.rs), [`native_charts.rs`](../src/pptx_layout/tests/native_charts.rs), [`stand_ins.rs`](../src/pptx_layout/tests/stand_ins.rs) |
| EMF and WMF pictures | ✅ | [`metafile`](../src/metafile/mod.rs) | [`tests.rs`](../src/metafile/tests.rs) |
| Shapes and pictures of the binary formats (Office Art) | ✅ | [`odraw`](../src/odraw/mod.rs) | [`tests.rs`](../src/odraw/tests.rs) |
| Text layout engine (shaping, line breaking, tabs, right-to-left text, fallback) | ✅ | [`text`](../src/text/mod.rs) | [`breaking.rs`](../src/text/tests/breaking.rs), [`tabs.rs`](../src/text/tests/tabs.rs), [`hit.rs`](../src/text/tests/hit.rs), [`render.rs`](../src/text/tests/render.rs), [`right_to_left.rs`](../src/text/tests/right_to_left.rs), [`script_fallback.rs`](../src/text/tests/script_fallback.rs); example [`text_layout`](../examples/text_layout.rs) |
| Metric-compatible fonts: Carlito (Calibri), Caladea (Cambria), Liberation Sans, Serif and Mono (Arial, Times New Roman, Courier New), real bold and italic; feature `bundled-fonts`, on by default | ✅ | [`fonts`](../src/fonts.rs), [`fonts/`](../fonts/README.md) | [`fonts.rs`](../src/text/tests/fonts.rs), [`tests_autosize.rs`](../src/xlsx/view/tests_autosize.rs) |
| Display list → PNG (`tiny-skia`) and binary `AMBD` for canvas (v1; v2 adds hit regions, v3 shadows; a list is written in the lowest version it needs) | ✅ | [`display`](../src/display/mod.rs) | [`raster.rs`](../src/display/tests/raster.rs), [`codec.rs`](../src/display/tests/codec.rs), [`parity.rs`](../src/display/tests/parity.rs), [`shadow.rs`](../src/display/tests/shadow.rs); example [`display_list`](../examples/display_list.rs) |
| Display list → PDF (paths, clips, transforms, opacity groups, PNG images and JPEG kept as DCT, text in embedded TrueType subsets with ToUnicode, link annotations, outline/bookmarks, Flate-compressed streams) | ✅ | [`display::pdf`](../src/display/pdf/mod.rs) | [`pdf.rs`](../src/display/tests/pdf.rs), [`pdf_nav.rs`](../src/display/tests/pdf_nav.rs), [`pdf_state.rs`](../src/display/tests/pdf_state.rs), [`pdf_cjk.rs`](../src/display/tests/pdf_cjk.rs), [`fonts.rs`](../src/display/pdf/fonts.rs); example [`display_pdf`](../examples/display_pdf.rs) |
| Limits on zip size, ratio, part count and depth against hostile files | ✅ | [`zip_limits`](../src/zip_limits.rs) | [`tests.rs`](../src/zip_limits/tests.rs), [`tests_broken.rs`](../src/preview/tests_broken.rs) |
| Document properties: title, author, last modified by | ✅ | [`core_props`](../src/core_props.rs) | [`core_props_tests.rs`](../src/core_props_tests.rs) |

## Activity port v1

`amba_office::activity::event::ActivityEvent` is the wire shape a host emits when something writes
(or is about to write) an office file: `{ v: 1, source: { kind, id, label? }, file: { relPath, projectId?,
kind, version? }, phase: intent | applied | external_change, seq, at, targets, revisionId? }`, camelCase.
Types only, no IO. The JSON Schema is [`schema/activity-event.v1.json`](../schema/activity-event.v1.json); a test keeps it in step with
the types. A new optional field stays v1; changing or removing a field is v2. `source.id` is opaque
and `source.label` is display text only: never use either for a permission check.

## Roadmap

What comes next, release by release: [ROADMAP.md](https://github.com/ltdangkhoa/amba-office/blob/main/ROADMAP.md).

Changes: [CHANGELOG.md](../CHANGELOG.md) · versioning and MSRV: [POLICY.md](POLICY.md).
