# Changelog

All notable changes to `amba-office` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a
minor version may break the API; see [docs/POLICY.md](docs/POLICY.md).

## [Unreleased]

### Added

- Calculated: `KURT`, `TRIMMEAN`, `PERCENTRANK`, `PERCENTRANK.INC`, `PERCENTRANK.EXC`, and `TREND` at one place.
- Calculated: `OFFSET` and `INDIRECT`. What they read is known only when they are calculated, so they are
  calculated at every edit, after the cells they may read. The text of `INDIRECT` may be a defined name for cells; its
  `R1C1` style and distances that are an array have no value.
- Formulas of conditional formats and data validation take ranges and every function that is calculated
  (`COUNTIF($A$2:$A$90,$A2)>1`, `$B2>AVERAGE($B:$B)`, `MOD(ROW(),2)=0`, `$C2<TODAY()`), defined names and cells of other sheets (`$B2>Limit`). The rules that
  spreadsheets keep in the `x14` extension for that, with their format, are shown.
  A number alone is an answer too. Without a certain value, and with `OFFSET`, `INDIRECT`, `SUBTOTAL` or `RAND`, a conditional format shows nothing and a
  value is not checked. A sheet keeps the cells its rules have read until a value changes; other implementors of
  `cond_format::CellLookup` can do the same (`rule_cells`) and say which cells have a formula without a value (`for_each_cell`).
- Lists of data validation that a formula finds: by another cell (`INDIRECT($A2)`, `IF`, `CHOOSE`), growing with their values (`OFFSET`, `INDEX`, also
  behind a defined name), and the columns of a table by `INDIRECT`. They offer and check the cells they come to for the cell asked.
- `new_file::workbook`, `new_file::document` and `new_file::deck` make an empty `.xlsx`, `.docx` or `.pptx` file, without a title
  or an author.
- `delimited::to_xlsx_named` converts a delimited file to a workbook whose sheet has the name given.
- `Op::SetLinesHidden` (`{"op": "set_lines_hidden", "sheet": "Data", "rows": "4:6", "hidden": true}`, or `"cols": "B:C"`) hides
  rows and columns and shows them again with the size they had. Formulas with `SUBTOTAL` or `AGGREGATE` are calculated again.
- `Op::SortRange` sorts by several columns: `"then": [{"key": "C", "descending": true}]` orders the rows that are equal in `key`.
  In code: `SortSpec::keys`, `sort::sort_order_by`. A table keeps them all in its sort state.
- A level of a sort may go by a colour of the fills or the texts instead of the values, put on top or at the bottom:
  `"color": {"cell": true, "color": "FFEB9C", "rows": [2, 5]}` of `Op::SortRange`, where `rows` are those whose cell shows it.
  In code: `SortKey::color`. `SortKey` is no longer `Copy`.
- Filters by dates: `FilterColumn::dates` and `SheetFilterChange::Set { dates }` hold whole years, months, days and times
  (`filter_criteria::DateGroup`), which were kept and not evaluated before. A filter by a cell with a date keeps the date, not its text.
- Filters by the colour of the fill or text: `FilterColumn::color` and `SheetFilterChange::Color`. Cells pass by the colour they
  show, a conditional format's too, not a table style's. `filter_plan::with_colors` looks up the colours that a file names.
- Filters by the icon of a conditional format: `FilterColumn::icon` and `SheetFilterChange::Icon`. One whose icon no cell shows is
  kept with the rows it hides, and not applied again.
- `Op::EditConditionalFormats` (`{"op": "edit_conditional_formats", "sheet": "Data", "change": "add", "range": "B2:B40", ...}`) adds,
  changes, deletes and reorders the conditional formats of a sheet, and clears those of a range or of all of it. It writes every
  kind that is shown, icon sets and data bars too. In code: `cf_edit::CfChange`.
- `Op::SetDataValidation` (`{"op": "set_data_validation", "sheet": "Data", "range": "B2:B40", "rule": {"kind": "whole", ...}}`) gives
  cells one rule of data validation in place of those they had, or none without `rule`. In code: `dv_edit::DataRule`.
- `ViewWorkbook::data_rule` reads the rule of a cell, of any kind, and `data_rule_allows` tells whether it allows what is typed:
  whole numbers, numbers, dates, times, text lengths, lists and simple formulas. It says `None` when it cannot tell.
  `view::parse_data_rules` reads all those of a sheet.
- `Op::RenameDefinedName` (`{"op": "rename_defined_name", "name": "Rate", "to": "Tax"}`) gives a defined name another name in the whole
  file: formulas, other names, conditional formats, data validation, links, tables, charts, pivot sources and controls. In code:
  `Workbook::rename_defined_name`. `ViewWorkbook::named_cells` tells which cells a name stands for, and
  `names::with_fixed_references` writes typed references as a name keeps them.
- A filter is cleared whole, applied again on the values the cells have now, and set by what a cell shows:
  `filter_plan::SheetFilterChange::ClearAll`, `Reapply` and `CellValue`, which turns a filter on where there is none.
  `filter_plan::plan_table_filter` plans every change for the filter of a table.
- Numbers that are stored as text are told: `numfmt::number_in_text`, `ViewSheet::number_stored_as_text`, and in a tile the flag
  `tile_codec::CELL_NUMBER_TEXT` of a text cell, which older renderers do not look at. Cells that the file ignores
  (`<ignoredErrors>`) are left out, and `Op::IgnoreNumberText` (`{"op": "ignore_number_text", "sheet": "Data", "range": "B2:B40"}`)
  adds to them. `EditScope` names them `Obj::IgnoredErrors`.
- 93 more functions are calculated. `LET`, whose variables are put in place of their values. `AGGREGATE`, which leaves errors and hidden rows out.
  Statistics: `GEOMEAN`, `HARMEAN`, `MODE`, `MODE.SNGL`, `AVEDEV`, `DEVSQ`, `SKEW`, `SKEW.P`,
  `STDEVP`, `VARP`, `AVERAGEA`, `MINA`, `MAXA`, `STDEVA`, `STDEVPA`, `VARA`, `VARPA`, `FORECAST`, `FORECAST.LINEAR`, `SLOPE`,
  `INTERCEPT`, `CORREL`, `PEARSON`, `RSQ`, `STEYX`, `COVAR`, `COVARIANCE.P`, `COVARIANCE.S`, `SUMXMY2`, `SUMX2MY2`, `SUMX2PY2`. Arrays: `TAKE`, `DROP`, `CHOOSECOLS`, `CHOOSEROWS`, `VSTACK`, `HSTACK`, `TOCOL`, `TOROW`,
  `WRAPROWS`, `WRAPCOLS`, `EXPAND`, `TEXTSPLIT`. Texts: `TEXTBEFORE`, `TEXTAFTER`, `FIXED`, `T`, `NUMBERVALUE`, `ADDRESS`,
  `DATEVALUE`, `TIMEVALUE`. Money: `RATE`, `EFFECT`, `NOMINAL`, `RRI`, `PDURATION`, `XNPV`, `XIRR`, `MIRR`, `CUMIPMT`, `CUMPRINC`, `SYD`, `DB`, `DDB`.
  Numbers: `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`, `DEGREES`, `RADIANS`, `FACT`, `COMBIN`,
  `PERMUT`, `GCD`, `LCM`, `BASE`, `DECIMAL`, `DEC2BIN`, `DEC2OCT`, `DEC2HEX`, `BIN2DEC`, `OCT2DEC`, `HEX2DEC`, `ROMAN`, `ARABIC`.
  As with the others, what depends on the region or is not certain gives no value, and the file keeps the one it has.
- `delimited::to_ods` makes a new `.ods` file of a delimited file: values, percentages, dates, texts and column widths.
- `Op::Calculate` (`{"op": "calculate"}`) calculates every formula of a workbook. `ViewWorkbook::values_wait` and
  `RecalcStats::values_wait` say that a workbook is calculated by hand and that formulas may have an old value.
- `stop::Stop` also ends an edit (`edit_xlsx_bytes`) and its check (`verify_xlsx_edit`): the parts being read, the formulas
  being calculated and the check stop soon after it says so, and nothing of the result is given.
- `RecalcStats::out_of_time` says that the time was over before every formula had its turn, and
  `unresolved_errors` how many of the formulas without a value have their error in the file.
- `add_chart` makes every type of `CHART_TYPES`: stacked and 100% ones, doughnut and scatter too, with up to 255 series.

### Changed

- The axes of a chart made by `add_chart` show numbers and dates in the format of their cells. Before, the values were always `#,##0`, so
  that 25% was 0, and dates were numbers.
- A workbook that is set to manual calculation (`calcMode="manual"`) is treated as such: an edit calculates only the formulas
  it writes and those without a value. The others keep theirs until `Op::Calculate`. Every edit calculated them before.
- **Breaking:** `Op::SortRange` has the new field `then`. `SortSpec` has `keys` in place of `key_col` and `descending`, and is no
  longer `Copy`.
- **Breaking:** `FilterColumn` and `SheetFilterChange::Set` have the new field `dates`, `FilterColumn` also `color`, `FilterCell` `fill` and `ink`.
- **Breaking:** `view::DefinedName` has the new field `hidden` and is `#[non_exhaustive]`.
- **Breaking:** `SheetFilterChange` has new variants and is `#[non_exhaustive]`.
- **Breaking:** `RecalcStats` has the new field `values_wait` and is `#[non_exhaustive]`: read its fields, or start from
  `RecalcStats::default()`.
- An edit calculates the formulas that read what it changed, on every sheet, and then those that read a formula with another
  result, instead of every formula of the changed sheets and of those that name them. A lookup in a list of thousands of
  rows no longer brings with it all that reads the lookups. `RecalcStats::evaluated` counts fewer formulas. Calculated as
  before are a workbook whose saved values cannot be relied on (one that a library wrote without calculating it, or that was
  saved with a calculation outstanding), one with dynamic arrays on the changed sheet, and an edit that changes a table.
- Hiding rows, by hand or with a filter of the sheet or a table, calculates `SUBTOTAL`, `AGGREGATE` and what reads them.
- Freezing rows and columns, and renaming a sheet whose name no formula reads as a text (`INDIRECT`, `CELL`), calculate
  nothing.
- A formula over a cell that cannot be calculated here follows its other inputs now, as long as nothing that cell reads has
  changed: the cell has the value of the file. It kept its old value before.
- `edit_cells_fast` takes edits of a sheet that others read, as long as they read none of the cells that change, and sheets
  whose formulas have structured references (`Sales[Qty]`). In a workbook of ten sheets and 130,000 formulas such an edit
  takes 0.2 s in place of 1.6 s. A workbook with more than 100 formulas that wait for a calculation (`ca="1"`) is calculated
  by the engine once.
- `edit_linked_cells_fast` takes edits of cells that other sheets read, and formulas that read other sheets: only what comes to
  another value is calculated on, and each sheet that changed is spliced (`CellPatch::others`), with
  `gate_cells::verify_linked_patch` for the check. It also takes workbooks with `TODAY` or `NOW` and, unless the edit reaches
  them, array formulas. In a workbook of ten sheets and 150,000 formulas a cell that nobody reads takes 0.3 s and one that
  thousands of formulas read 0.5 to 0.9 s, in place of 1.7 to 2 s.
- An edit of a workbook of many sheets reads up to four of them at a time: a sixth faster with ten sheets.
- `verify_xlsx_edit` passes over the cells of sheets that did not change also when the edit added a text to the shared ones,
  and its second reader does not read them either.
  Sheets where only results saved with formulas changed are passed over by the comparison, which never looked at those results.
- `evaluator::SheetGrid::external` holds each sheet in an `Arc`, so a workbook of many sheets is no longer copied for each of
  them.

### Fixed

- The first edit of a workbook that was never calculated, as libraries write them with 0 for every formula,
  calculates all its formulas. Only those that read the edited cell were, and the others stayed 0. The file then
  says that it is calculated (`calcCompleted="1"`), so that the next edits are as fast as in any other workbook.
- A view reads the values of a filter up to 4 MB of them. Of a larger filter it tells the range and the columns
  (`FilterColumn::other`), and no longer takes gigabytes.
- A PNG of more than 100 million pixels is left out of a rendered page and of a PDF, as large JPEGs are: a small file could take
  gigabytes with one.
- A slide that the file names and that cannot be read was left out of the deck, and the slides after it took other numbers
  than an edit has for them. An empty slide keeps its place now, and `Slide::unreadable` says so.
- A file whose XML is nested thousands of elements deep ended the stack of the thread that read or edited it, and with
  it the process. A part is read at most 256 elements deep now, as it was for a preview already, and is refused above.
- A calculation whose time was over between two sheets did not say so, and its formulas without a value were not named as waiting.
- A list of data validation whose range is not fixed (`A2:A9` and not `$A$2:$A$9`) moves with the cell that has it.
- A conditional format that compares a cell with a value is not shown for a cell with an error, which counted as a text.
- A shape that shows a cell and a form control that is linked to one follow it when rows, columns or cells are inserted, deleted
  or moved, when its sheet is renamed, and on a copy of their sheet. Before, they could show or write another cell.
- A cell with data bars and icons by conditional formats shows both, and a colour scale that counts before another rule's fill is
  shown in its place. `CellMatch` and `PaintedCell` have the new field `bar`, `CellMatch` also `before_fill`.
- Conditional formats for dates of yesterday, the last 7 days, last week or last month are shown.
- Changing one criterion of a filter showed rows again that a criterion by colour or icon hides. They stay hidden until that
  criterion is cleared.
- A text criterion of a filter with `*` or `?`, such as "contains 5", took numbers for texts. It leaves them out now, as a
  spreadsheet does, and "does not contain 5" keeps them.
- The variables of a `LET` or `LAMBDA` that is written by an edit have the prefix `_xlpm.` in the file; a spreadsheet showed
  `#NAME?` without it. They are shown without it.
- `SUBTOTAL` over cells of another sheet counted the subtotals there a second time, and the rows that are hidden:
  `SUBTOTAL(9,Data!A1:A4)` with a subtotal in A3 was too large. A view told the time (`ViewWorkbook::with_clock`) counted
  subtotals twice on the same sheet too. Such cells in files saved before are right again once they are calculated.
- In a sheet whose rows are hidden by default (`zeroHeight`), a row that is listed without a size was shown by Excel and hidden
  by the view.
- An edit through `edit_cells_fast` left the old value of a formula that reads more than its text names:
  `SUMIF(A1:A9,1,B1)` when `B5` changed, and `SUM(A1:INDEX(B1:B9,5))`. One over several sheets (`Jan:Mar!A1`) was not marked
  as out of date.
- A formula with a deleted reference that names its sheet (`Data!#REF!`) was taken for one that reads unknown cells, and
  calculated at every edit.
- A sheet whose XML is past 256 MB because whole rows are formatted could be opened but not edited. Values, formats, merges,
  links, comments, sizes and the freeze are written now: its empty formatted cells are copied as they are, and
  `verify_xlsx_edit` checks that they were. Inserting rows, sorting and copying such a sheet are still refused.

## [0.13.1] - 2026-12-29

### Fixed

- CSV: `delimited::to_xlsx` changed the last digits of card numbers and codes with more than 15 digits, when the view has a
  `Typing`: `9704123456789012345` became `9704123456789012480`. `Typing::type_field` reads such a number as text now, so it is
  copied as it is, and it is no longer in the sum of a selection.

## [0.13.0] - 2026-12-28

CSV and TSV files are edited in place. What a host changes is in [Moving to 0.13](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#moving-to-013).

### Added

- `delimited`: `ViewOptions` takes the `encoding` of a file, the `legacy_encoding` for one that is not UTF-8 (Windows-1258
  before, and still the default) and `keep_spaces`. `TextEncoding` has Windows-1252, Shift_JIS, EUC-KR and GB18030 too, with
  `name`, `from_name` and `ALL`. A first line `sep=;` names the delimiter, is no row and stays in the file.
- `delimited::MAX_COLS` and `MAX_FIELD_BYTES`: what a view shows of a record and a tile of a field.
  `DelimitedView::cuts_columns` tells of the first; `EditError::TooLong` refuses to replace a field that is shown in part.

### Fixed

- CSV: a quote inside a field that does not start with one, as in `5" pipe,x`, hid the delimiters after it, so the next fields
  were read as one.
- CSV: the delimiter is no longer looked for inside quotes, and a title line without any does not decide it.
- CSV: an edited record kept the text of its other fields but not their bytes, so bytes that are no character in the file's
  encoding became `�`, and some letters with two marks in Windows-1258 made the save fail. They are copied now.
- CSV: a row or a field added after a quote that is never closed became part of that field.
- CSV: in a file with both `\r` and `\n` line ends, an emptied row after a `\r` was gone.
- CSV: in Shift_JIS, EUC-KR and GB18030, a delimiter after half a character is a delimiter.
- CSV: a typed title such as `Total, VND, 2026` in a file with semicolons made the next reading split it at commas. It is
  written in quotes then. A first row that reads as `sep=;` after an edit is no longer taken for the line that names the
  delimiter.
- CSV: a row added to a file that is only a line `sep=;` without a line end was written into that line.

## [0.12.1] - 2026-12-28

### Added

- `evaluator::OUT_OF_TIME` is the reason of a formula whose turn did not come before the time for a recalculation was over.
  `RecalcStats` gives it in `unresolved` and `unresolved_cells`, where such a formula was "not computable here".

### Fixed

- A workbook with very many lookups in long ranges is recalculated much faster. `VLOOKUP`, `MATCH`, `XLOOKUP` and `XMATCH` with an
  exact match, and `SUMIF`, `COUNTIF`, `AVERAGEIF`, `SUMIFS` and the like with an equal value, read a column once, not once for
  each formula, also in criteria ranges of several columns; a sum asked for again is not added up again. In a test workbook of
  170,000 formulas the calculation ran into its limit of 5 seconds after an edit, and tens of thousands of formulas kept their
  old value, marked to be calculated later. Now it takes about a second, and all of them get the new one. The values are the
  same as before.
- After an edit, a `VLOOKUP`, `HLOOKUP`, `MATCH`, `XLOOKUP` or `XMATCH` with an exact match that finds nothing gets its `#N/A`,
  and `SUMIF`, `COUNTIF` and the like over a column with such a cell have a value. Before, all of these kept their old value,
  marked to be calculated later. A lookup stays so where a spreadsheet may find something: a cell with an error that is not
  certain, a text that differs only by accents or characters that are not seen, wildcards, an approximate match.
- A deleted reference with the name of its sheet, `Sheet1!#REF!`, is `#REF!` like one without. A formula with it had no value.
- `SUMIF` and the like go past an error that `CONCATENATE` or `TEXT` takes from an argument, or a lookup from the
  value it looks for.

## [0.12.0] - 2026-12-27

Nothing here breaks code written for 0.11. What a host changes in the session and the npm packages is in
[Moving to 0.12](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#moving-to-012). New beside the engine is the crate
[`amba-office-tauri`](https://github.com/ltdangkhoa/amba-office/blob/main/crates/amba-office-tauri/README.md): the Rust side of the editors in an app on Tauri 2.

### Added

- `stop::Stop` gives up a read: with a deadline or a `preview::Cancel` token, what its `run` reads or lays out ends soon after
  the time is over or the token is cancelled. `stop::stopped()` tells a cache not to keep what was read.
- `gauge::document_xml_bytes` and `gauge::deck_slides` tell how large a Word file or a deck is inside before it is read. The
  bytes are counted while unpacking, so a package that declares less than it has is found out.
- `pptx_layout::layout_pptx_first` draws the first slides of a deck without reading the others.

### Changed

- A deck of many slides is drawn faster: the time grows with the number of slides and no longer with its square. The first
  2,000 slides of a deck of 4,000, which is as many as are drawn, took 4.1 s and take 0.3 s.
- Laying out a Word file takes less memory. The peak of a file with 16 MB of text went from 1,280 to 1,140 MB, that of
  its first pages from 250 to 195 MB.
- A build without the feature `bundled-fonts` gives a sheet the column widths it has with it, for Calibri, Cambria, Arial,
  Times New Roman and Courier New: the crate keeps the widths of their letters as numbers. Before, the
  columns of a workbook in Calibri 11 were 14 % wider. Row heights for wrapped text are counted with the same numbers;
  a rare text still breaks into a line more or less. A printed number turns into `#`s at the same width
  of its column. With the feature nothing changes.

## [0.11.0] - 2026-12-27

### Breaking

- `numfmt::Locale` is a struct: a `Language` with the signs of numbers and dates beside it
  (`NumberLocale`). `Locale::EnUs` and `Locale::ViVn` still name the two there were, so passing one is
  written as before; a `match` on them asks `Locale::language()` now. JSON of a language alone is still
  a tag such as `"vi-VN"`; with other signs it is `{"language": …, "numbers": …}`.
- `Locale::group()` gives an `Option<char>`: `None` for a person who groups nothing.
- `SlideOptions` and `DeckPdfOptions` have a field `numbers`, the signs of numbers on charts; `None` takes
  those of the language.
- `display::Image::data` is an `ImageBytes`: it reads as a `[u8]`, and `.into()` makes one of a `Vec<u8>`.

### Added

- `DisplayListBuilder::shared_image` draws a picture of another list without copying its bytes.
- 74 worksheet functions are calculated that had no value before. Where it is not certain what a spreadsheet
  answers (listed in the documentation of each module), a formula still has none.
  - Choosing and texts: `IFS`, `SWITCH`, `CHOOSE`, `TEXTJOIN`, `SUBSTITUTE`, `REPLACE`, `SEARCH`, `FIND`,
    `PROPER`, `REPT`, `CHAR`, `CODE`, `UNICHAR`, `UNICODE`, `CLEAN`, `NA`.
  - Numbers: `LARGE`, `SMALL`, `RANK`, `RANK.EQ`, `RANK.AVG`, `MEDIAN`, `STDEV`, `STDEV.S`, `STDEV.P`,
    `VAR`, `VAR.S`, `VAR.P`, `PERCENTILE`, `PERCENTILE.INC`, `PERCENTILE.EXC`, `QUARTILE`, `QUARTILE.INC`,
    `QUARTILE.EXC`, `CEILING`, `CEILING.MATH`, `FLOOR`, `FLOOR.MATH`, `MROUND`, `TRUNC`, `SIGN`, `PI`,
    `EXP`, `LN`, `LOG`, `LOG10`, `ISEVEN`, `ISODD`, `QUOTIENT`, `EVEN`, `ODD`, `SUMSQ`.
  - Payments and time: `PMT`, `PV`, `FV`, `NPER`, `NPV`, `IRR`, `SLN`, `IPMT`, `PPMT`, `TIME`, `HOUR`,
    `MINUTE`, `SECOND`, `WORKDAY`, `WORKDAY.INTL`, `NETWORKDAYS.INTL`, `ISOWEEKNUM`, `DAYS360`, `YEARFRAC`.
  - Places: `LOOKUP` in a row or a column, `ROW`, `COLUMN`.
- `numfmt::NumberLocale`: the decimal and the grouping sign, the order of a short date and the sign
  between its parts. `Locale::with_numbers` puts them beside a language, so that an English page can show
  `1.234,5`. `NumberLocale::from_signs` takes what a system says of its region.
- `numfmt::read_input` with `InputSource::Typed` or `InputSource::Pasted`: a number by the signs of the person.
  `parse_input` is the reader of typed text.
- `numfmt::stored_formula`: a formula as a person types it, in the form a file has it in. With a `;` between
  arguments, or outside every call of a function, a comma in a number is the decimal sign of a person who has it.
- `TODAY()` and `NOW()` are calculated when the host says what time it is (`clock::LocalTime`, local date and time;
  the crate reads no clock or time zone for a formula). Without that, everything is as before.
  - `ViewWorkbook::with_clock`: the view shows today's value of these formulas and of all that depends on them, on
    every sheet, instead of the one in the file. A cell that cannot be calculated with certainty keeps the saved value
    and counts as out of date (`ViewSheet::is_outdated`). Opening never changes a file.
  - `edit::edit_at`, `edit_styles_at`, `edit_xls_at`, `edit_locked_xls_at`, `edit_xlsb_at`, `edit_ods_at` and
    `cell_patch::edit_cells_fast_at`, `style_patch::edit_styles_fast_at`: an edit at a moment, which writes the values of
    that moment. `Workbook::set_clock` and `Workbook::may_ask_for_time` for callers of `recalc`.
  - Not calculated, so kept and marked: defined names for a formula that holds more than `TODAY()` or `NOW()` alone,
    formulas with `INDIRECT` or `OFFSET` in a workbook that asks for the time, arrays entered as such, and in a view a
    spilling array whose size would change.
  - In `amba-office-session`, `Ports::with_clock` does this for every open file and every write.
- `encrypted` (feature `encryption`, on by default): opens password-protected `.docx`, `.xlsx`, `.pptx`
  and `.xlsb` with agile encryption (AES with SHA-1, SHA-256, SHA-384 or SHA-512) and standard encryption
  (AES with SHA-1). Wrong password, encryption that is not read, and a damaged file are three
  errors. `encrypted::Limits` bounds the rounds of hashing, and a `Cancel` token stops them.
- `encrypted::relock` encrypts an edited package again, with the password, cipher and rounds of the file it came
  from, and new keys, salts and IVs of the content. Streams beside the package, such as properties with a
  title and an author, stay as they are.
- `encrypted::Key::is_default_password`: the workbook has the password nobody chose.
- `offcrypto::is_protected`: whether an `.xls`, `.doc` or `.ppt` says that it is encrypted, also with an
  encryption that is not read or with damage behind the place that says so. `lock_of` has no answer for these.
- `preview::Document::open_with_password`, for these files and for protected `.doc`, `.xls` and `.ppt`.
  New errors `WrongPassword` and `UnsupportedEncryption`, new limit `Limits::max_spin_count`.

### Changed

- **A formula in an operation may have `;` between its arguments, and the file gets `,`**: in cells, appended rows, names,
  validations and conditional formats. Before, the file got the `;`, which other programs report as damage. Numbers in
  operations have a `.`, so a comma that could be a decimal sign beside such a `;` is refused with the way to write it:

  | Given | In the file before | Now |
  |---|---|---|
  | `=IF(A1>1;2;3)` | `IF(A1>1;2;3)` | `IF(A1>1,2,3)` |
  | `=IF(A1;1,5;2)` | `IF(A1;1,5;2)` | refused: 1.5, or 1 and 5 |
  | `=ROUND(1,5)`, `=SUM({1;2})` | as given | the same |

- **Typed numbers are read by the person's signs, not by guessing.** The text for editing has the same signs, so
  it reads back as the same number. With US English signs all but amounts with a currency mark is as it was:

  | Signs | Typed | Before | Now |
  |---|---|---|---|
  | `1.234,5` (Vietnamese) | `12,345` | 12345 | 12.345 |
  | `1.234,5` (Vietnamese) | `1.234` | 1234 | 1234 |
  | `1.234,5` (Vietnamese) | `12.5`, `1,234,567` | 12.5, 1234567 | the same: only one reading |
  | `1.234,5` (Vietnamese) | `$1,234` | 1234 | 1.234 |
  | `1,234.5` (US English) | `€1.234`, `5.000 ₫` | 1234, 5000 | 1.234, 5 |
  | `1,234.5` (US English) | `1,234` | 1234 | 1234 |

  | 12.345 | Before | Now |
  |---|---|---|
  | shown for editing in Vietnamese | `12.345` | `12,345` |

  Pasted numbers are read as before, and the person's own grouping sign is read too. The three
  kinds of space are one sign, so are `'` and `’`, and `−` (U+2212) is a minus. Format codes, formulas, files
  of comma-separated values and all that a program passes as a number keep `.` for the decimals.
- Find and replace look for and write the text of the cell editor: in Vietnamese `12,34` is found in 12.345,
  `12.34` is not.

### Performance

- Printing a sheet and writing it as PDF opens each font once, not for every cell: 5,000 rows of 8 columns take
  0.5 s where they took 1.5 s, and 0.7 s instead of 4.4 s without the feature `bundled-fonts`. Any other short text
  that is laid out with a large font is faster too.
- The pages of a document, the slides of a deck and a PDF of them hold the bytes of a picture once, however many
  pages show it. Each page had a copy.

### Fixed

- `IFERROR` and the `IS` functions around a function or an operator of a range (`=IFERROR(A1:A9*1,0)`) have no value
  where a text in the range may be a number or a date for a spreadsheet, as with a single cell. The fallback was
  given beside "1/2/2025".
- `NETWORKDAYS` reads its holidays as `NETWORKDAYS.INTL` does: a date as a text (`2026-01-02`) is a holiday, and a
  text that is no date is an error. Both were left out.
- A range where one value is needed (`=EDATE(A1:A2,1)`) has no value. When the range had one number, that was taken.
- `LEN`, `LEFT`, `RIGHT` and `MID`, and the new `FIND`, `SEARCH` and `REPLACE`, have no value for a text with an
  emoji or another character outside the basic plane: some workbooks count it as two characters and others as one,
  and `=LEN("a😀")` was always 2. All other texts, Vietnamese and Chinese among them, are counted as before.
- Pivot tables in a workbook that counts its days from 1904 have dates again: they are created with them, grouped by
  years, quarters and months, and refreshed.
- Conditional formats in a workbook that counts its days from 1904: rules such as "today" and "last 7 days", and
  dates as texts in formulas, took its days for days of the 1900 system.
- The number format `?,?????????` leaves a blank for each separator too: 1234567 has four blanks before it, not three.
- A formula that reads a cell which an array formula without a value here may fill (`=SORT(TAKE(A1:A9,3))`) has no
  value, in every sheet; its saved value stays. The cell counted as empty, and the formula calculated with 0.
- A formula that reads an array formula of the older kind (Ctrl+Shift+Enter) keeps its saved value where that array
  has another value after an edit, or none here. It was calculated with the array's old values.
  Limit: with an array that has no value here the formula keeps its saved value after every edit that calculates the
  sheet, also when the edit changed nothing that the array reads. Data tables are read with their saved values as before.

## [0.10.2] - 2026-12-26

### Security

- A small `.docx` or `.pptx` file could take gigabytes of memory when its pages were laid out, because the same
  content was drawn again on every page or slide: a header or footer higher than the page, the heading rows of a
  table, the shapes of a slide layout. This is now bounded; the new limit is under *Changed*. Hosts that open files
  they do not trust should update.
- `amba-office-view` 0.1.1: a slide with thousands of text boxes took a time that grew with the square of their
  number (7.1 s for 4 MB of shapes, now 0.6 s) when a host asked for the deck's layout with its lines. The answers
  are the same.

### Changed

- Of a header or footer higher than the page, only the part that reaches into the page is drawn.
- Content that repeats is drawn again up to a total of 8,000,000 characters for one document, in which a shape
  counts as 16 characters and pictures count by their size, 2 GiB of them at most. Beyond it the document ends
  there, with `truncated` set as for a document with too many pages. Ordinary documents do not come near it.

## [0.10.1] - 2026-12-26

### Security

- A damaged or crafted `.xls`, `.doc`, `.ppt` or `.xlsb` file of a few megabytes could take memory and time far
  above its size when it was opened. Both are now bounded; the new limits are under *Changed*. Sound files
  are read as before.

### Fixed

- A very large `.ods` could open with its last sheets empty, and a copy as `.xlsx` was saved like that. Empty cells
  with a format counted towards the limit of 5,000,000 cells; now only cells with a value or a formula do. The
  format of empty cells is kept for another 5,000,000. An `.ods` above the limit has `Report::truncated` as before,
  and an edit of it is refused with the code `ods_too_large`.
- **Some formulas give another answer than before, now the right one.** Two numbers that differ in one of the
  15 digits a sheet keeps are different, however small the difference. Until now a small difference was lost:

  | Formula | Before | Now |
  |---|---|---|
  | `=ROUNDDOWN(1234567.9999,0)` | 1234568 | 1234567 |
  | `=ROUNDUP(1234567.0001,0)` | 1234567 | 1234568 |
  | `=ROUND(2.4999999999,0)` | 3 | 2 |

  This also changes:
  - comparing and searching: `=`, `<`, `>`, `IF`, `AND`, `OR`, `NOT`, `COUNTIF`, `SUMIFS`, `MATCH`, `VLOOKUP`,
    filters and conditional formats took numbers less than 0.000000001 apart for the same;
  - dividing by a number below 0.000000000001, which was `#DIV/0!`;
  - joining a number to a text: `=1234.0000000001&""` was 1234;
  - filling a series down, which kept nine decimals;
  - refreshing a pivot table: a very large total that changed a little stayed as it was.

  Results that were right stay as they are: `=ROUND(1.005,2)` is 1.01, `=ROUND(2.675,2)` is 2.68 and
  `=0.1+0.2=0.3` is TRUE.
- `=0.1+0.2-0.3` is 0, no longer 0.0000000000000000555. Computers cannot store such fractions exactly; where `+` or
  `-` is the last step of a formula and only that error is left, the result is 0. Inside a function or in
  parentheses it stays, as in the saved values of spreadsheets. So `=IF(SUM(A1:A9)=0,"even","not even")` can
  say "not even" where the sum shows as 0; `ROUND` around the sum helps.
- `COUNTIF`, `SUMIF`, `AVERAGEIF`, `COUNTIFS`, `SUMIFS`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` told an empty cell, an
  empty text and `"="` not apart as the criterion. An empty cell counts as 0: `=SUMIFS(C2:C9,A2:A9,F1)` with an
  empty F1 added what stands beside empty cells, and adds now what stands beside 0. `""` finds empty cells and the
  empty texts of formulas, `"="` only empty cells, `"<>"` all others. `=COUNTIF(A1:A10,"")` counts the rows below
  the last used one too.
- `AND`, `OR` and `XOR` left out the empty cell that a `VLOOKUP` or `HLOOKUP` finds. It counts as FALSE:
  `=AND(TRUE,VLOOKUP("a",A1:B9,2,FALSE))` is FALSE when the cell beside "a" is empty, and was TRUE.
  `AVERAGE`, `COUNT`, `COUNTA`, `MIN`, `MAX` and `PRODUCT` of such a cell have no value, as before with a
  function that is not known.
- `EDATE` of an empty cell was a day too late: `=EDATE(A1,1)` is 31, and was 32. Results at the end of February
  1900, which has a day too many in spreadsheets, and `WEEKNUM` of an empty cell have no value.
- `COUNT` leaves out an error among its arguments and `COUNTA` counts it, as they do with the errors of a range:
  `=COUNT(2,"A",#REF!)` is 1 and `=COUNTA(2,"A",#REF!)` is 3. Both were `#REF!`.
- Number formats, in cells and in `TEXT`: a comma right before the decimal point divides by 1,000 as one at the end
  does, so 1234567 in `#,.#,` is 1.2 and no longer 1,234.6. `m` behind `s` is minutes: `s:m` shows 53:23, and
  showed the month. Beside `[h]` or `[s]` a plain `h` or `s` has the whole time too: 3.5 in `[h] "of" h` is
  "84 of 84", and was "84 of 12".
- Formulas in a workbook that counts its days from 1904 took a day for one of 1900, four years and a day too
  early: `=YEAR(A1)` over 11 October 1952 was 1948 and is 1952. This goes for all functions of dates, for `TEXT` and for
  dates in texts and criteria. `DATE` of a year before 1904 has no value there. In such a workbook a new pivot
  table has numbers where dates were wrong, and one with dates is not refreshed.
- A date in `set_cells` and `append_rows` (`{"date": "1952-10-11"}`) was four years and a day too late in a workbook
  that counts its days from 1904. A date before 1904 is refused there.
- `cfb::Writer` writes the directory entries of storages as the format asks: the first sector is 0, not the end of
  a chain. A stream has no class and no times, and the root has no creation time.
- An `.xlsb` with many hyperlinks, notes or shared formulas opens and saves in time that grows with their number;
  20,000 links and notes on a sheet took minutes. The links of an `.xlsx` sheet are listed faster too.
- A `.doc` whose paragraphs share a large block of properties opens in a fraction of the time.
- A cell that reads an array formula of the older kind (Ctrl+Shift+Enter) over several cells whose first value is an
  error stays as it is. An edit made it an array formula with `#SPILL!`.

### Changed

- `docx_layout::TypedAsk::format`: an `end` behind the last character of its text counts on through the
  texts after it. Such a range was refused before. A page can so ask for the lines of text typed under a format, an
  Enter and what is typed behind it, before the file has any of them.
- `cfb::Compound::open` has two more limits and answers `CfbError::Limit` above them: storages nest at most 64
  deep, and the paths of all entries have at most 16 MB. Files of Office programs stay below 10 levels.
- The readers of compound files, `.xls`, `.doc` and `.ppt` refuse a damaged file whose streams, sheets, slides or
  persist objects are together much larger than the file, because they share their bytes.
- The pictures of an `.xls`, `.doc` or `.ppt` have at most 256 MB together once they are decoded; an `.xls` or
  `.ppt` that stores more than half of that may have twice what it stores. A picture above it is a labelled box that
  says so. In a `.doc` it was left out before.

## [0.10.0] - 2026-12-26

Two crates are new beside this one: `amba-office-session` (open files, locks, safe writes, undo) and
`amba-office-view` (the caret in a page of text), both 0.1.0. `amba-office-studio` in the repository
is an example app over all of them.

From this version on, `amba-office-render` and `amba-office-vue` have changelogs of their own.

### Breaking

What code written for 0.9 has to change. Most programs change nothing: files, operations, tile format and
features are as before, and no function has another signature.

- **Structs with new fields.** A literal that names every field needs the new ones. With
  `..Default::default()` it goes on compiling, also at the next field:
  - `pptx_layout::SlideOptions` (`lines`):
    before `SlideOptions { max_slides, hit_regions, locale }`,
    after `SlideOptions { max_slides, hit_regions, locale, ..Default::default() }`;
  - `docx_layout::LayoutOptions` (`lines`):
    before `LayoutOptions { max_pages, page_color, hit_regions, markup }`,
    after `LayoutOptions { max_pages, page_color, hit_regions, markup, ..Default::default() }`;
  - `evaluator::ExternalSheet` (`sure_errors`, `gap_errors`):
    before `ExternalSheet { values, errors, /* all others */ }`,
    after `ExternalSheet { values, errors, ..Default::default() }`. Both sets may stay empty; they say which
    of `errors` are certain and which are only a gap of the evaluator;
  - `docx::build::ParaSpec` (`start`):
    before `ParaSpec { text, list, /* all others */ }`, after `ParaSpec { text, list, ..Default::default() }`;
  - `docx::ops::DocScope` (`lists`) and `pptx::ops::DeckScope` (`motion`):
    before `DeckScope { shapes, /* all others */ }`, after `DeckScope { shapes, ..Default::default() }`.
    Hand the scope of an edit to the gate as it is: without these two fields it refuses new numbering and
    changed animations;
  - `docx::styles::StyleInfo` (`ind`), which has no default:
    before `StyleInfo { id, name, /* all others */ }`, after the same with `ind: None`.
- **Cells to write.** `xlsx::ops::CellSpec` has the new fields `error`, `runs` and `plain` and is
  `#[non_exhaustive]`; reading it from JSON is as before:
  before `CellSpec { cell, value: Some(v), /* all others */ }`,
  after `let mut spec = CellSpec::new(cell); spec.value = Some(v);`.
- **Error values.** `xlsx::cells::CellValue` has the new variant `Error` and is `#[non_exhaustive]`:
  before `match value { /* all variants */ }`, after the same with `CellValue::Error(e) => …` and `_ => …`.
  To write an error value: before `CellValue::Text("#N/A".into())`, which writes a text,
  after `CellValue::Error("#N/A".into())`.
- **Answers are `#[non_exhaustive]`.** Reading their fields is as before. A pattern that names all fields:
  before `let Slide { list, /* all others */ } = slide;`, after `let Slide { list, .. } = slide;`. A test
  takes such a value from the call that gives it, not from a literal. New fields in brackets:
  - layouts: `docx_layout::PagedDocument` (`lines`, `text_breaks`), `ParagraphFragment` (`text_range`,
    `keep_lines`, `keep_next`, `lone_lines`), `FragmentObject` (`text_at`), `Revision` (`text_range`) and
    `LayoutComment` (`text_start`, `text_end`); `pptx_layout::Slide` (`lines`), `SlideText` (`runs`) and
    `SlidePlaceholder` (`look`);
  - edits: `docx::para_edit::ParaEdited` (`text`), `pptx::para_edit::ParaEdited`,
    `edit::{Styled, EditedXls, EditedOds}`, `edit_docx::{DocEdited, EditedDoc}`,
    `edit_pptx::{DeckEdited, EditedPpt}`, `gate::ChangedCell`, and in `xlsx`
    `cell_patch::{PatchedCell, CellPatch, FastEdited}`, `filter_patch::{FilterPatch, FilterEdited}`,
    `style_patch::FastStyled`, `cell_diff::{CellSnap, CellChange}`, `number_check::NumberDiff`, `ops::OpIssue`;
  - reads, in `xlsx`: `tile_codec::DecodedTile` (`outdated`), `tile_codec::{DecodedStyle, DecodedCell}`,
    `pivot::PivotInfo` and `PivotPanel` (`refusal`),
    `pivot::{PanelField, PanelAxis, PanelValue, Refreshed}`, `threads::{ThreadEntry, CommentThread}`,
    `notes::{CellComment, CellLink}`,
    `view::{ComputedCell, SheetEntry, TileCell, Tile, SpillRange, ValidationList}`.
- **New Word content by hand.** `docx::build::Ctx` begins with a constructor:
  before `Ctx { styles, width, peers, /* all others */ }`,
  after `let mut ctx = Ctx::new(styles, width); ctx.peers = peers;`.

### Deprecated

These go in 0.11.

- `xlsx::pivot::Refusal`: use the enum `xlsx::pivot::PivotRefusal`, which `PivotInfo` and `PivotPanel` give.
- `docx::build::Ctx::bullet` and `Ctx::number`: add list items with the `insert_blocks` operation, which
  finds or adds the list itself. Until then they work as in 0.9 for content built with `Ctx::new`.

### Added

- render, vue: `CHANGELOG.md` in both packages.
- vue: `SlideMark` and `BURST_PAUSE_MS` for hosts.
- `fonts::LICENCES`: the licence texts of the bundled fonts with their names (`FontLicence`), for an app
  that shows them. It follows the features `bundled-fonts` and `fallback-fonts`.
- pptx: `DeckScope::motion` and `pptx::timing::MotionStep`, what the animations of a slide follow: shapes
  that are gone and paragraphs with other numbers. An edit declares it, and `verify_pptx_edit` works the
  animations out itself. A host that builds a `DeckScope` field by field has to give it.
- xlsx: `CellSpec::plain` (`"plain": true` in `set_cells` and in the cells of `set_range`): the formula is
  not typed but a copy of one stored plain, by a fill, a paste or an undo. It stays plain and takes from a
  range the cell of its own row or column. Without it a formula that needs an array becomes one, as when it
  is typed. A `value` beside it is the saved value the formula had: it stays, marked, where the formula has
  no certain value here.
- xlsx: `CellSpec::array` (`"array": true`): the formula is not typed but a copy of one stored as an array
  formula, put back by an undo. It is stored as when it is typed, and a `value` beside it is its saved value,
  as with `plain`. An array formula of a fixed range comes back as one that can grow.
- session: a filled or pasted formula, and one that an undo puts back, keeps the form of its source: one that
  was stored plain stays plain. `RawCell::plain` says it for fills and their undo, `EditedCell::previous_plain`
  (`previousPlain` on the wire, only when true) for typed cells, whose text goes back with `CellEdit::plain`.
  A pasted formula is taken as a copy when `PasteCell::style_from` names a cell that still has it; pasted
  from another file it is read as typed.
- session: `RawCell::error`: an error such as `#N/A` that stands in a cell without a formula is filled and put
  back as an error. It became a text, which is no error for `ISNA`. A filled formula without a certain value
  has none and shows that it could not be computed.
- render, vue: `SpreadsheetCellInput.plain`, `RawCell.plain`, `RawCell.error`, `previousPlain` of a written cell and
  `EditStep.cells[].beforePlain`, all optional. A host sends `plain` and `error` on to the session as they
  came, else a formula it undoes to is read as typed and an error as a text.
- xlsx: `view::ViewSheet::holds_array` and `array_formulas`: which formulas of a sheet are array formulas or
  data tables, and the cells each one fills.
- docx: `docx::para_texts::edit_texts`: new text for several paragraphs in one edit, each with the rules
  of a single one, all of them or none. The first text that cannot be written is named
  (`PlaceRefused`).
- docx: numbered lists of new blocks begin at the number they are given: `start` of a paragraph in
  `insert_blocks`, `replace_section`, `replace_body` and header or footer text
  (`docx::build::ParaSpec::start`), with `"list": "number"`, up to 32,767. The items behind it go on
  without one. The list keeps the look of the document's own definition. Lists behind the new blocks
  keep their numbers, except the rest of a list that items were added to, directly behind one of its
  items. A table cell takes `{"blocks": [...]}`, paragraphs and list items.
- docx: `docx::ops::DocScope::lists`, a `docx::new_lists::NewLists`: the numbering a batch added
  (`NewNum`, `NewDefinition`). `gate_docx::verify_docx_edit` accepts exactly that in the numbering part.
- docx: `docx::styles::StyleInfo::ind`, the indents a style sets, and `Styles::list_ind`, those of a list
  style.
- vue: `WordPort.unsent`, optional: the host keeps the text of comments and replies that are typed and
  not sent (`WordUnsent`, `WordCommentBox`), so that it can ask before a window closes. A new comment is
  kept by its paragraph. `WordUnsent.sent`, `landed` and `author`, optional: a text whose write was
  never answered goes from its box once the file has it for certain, signed by the user.
- render, vue: `CellActions.waiting`, `onWaiting` and `restore` (`CellWaiting`), and the same in
  `useSheetCellActions`: the text that is typed in the boxes of cells and not saved, for a host that
  keeps it when the view closes. Each entry says what it was typed for: the cell, the file's version
  (`fileVersion`) and what stood there. Text for which one of them is another one now goes to `onLost`,
  to be copied, and into no box; a note that is in the sheet exactly once is followed to its new cell.
- render, vue: a notice for notes and links that cannot be read (`canvas_notes_unread`): nothing is saved
  over a note that the box did not show.
- vue: a sheet name whose sheet is gone or changed says so beside its box (`sheet_rename_lost`).
- render, vue: the box of a cell's note or link keeps what is typed for its own cell. `CellActions.typing`
  takes the fields after every input (`typing` of `NoteDialog`), `dialog.typed` gives them back, and
  `CellActions.forget` drops them when another file is shown.
- `evaluator::stored_form`: how a formula has to be stored in a new file, plain, as a dynamic array
  (`SUM(A1:A3*2)`) or in neither form because it has several results (`A1:A3*2`). It is the rule the
  operations use for a typed formula, for a host that writes files with a library of its own. A
  function that always has one value, such as `MEDIAN`, `STDEV.S`, `TEXTJOIN` or `LARGE` with one
  place, is known there although it is not calculated.
- xlsx: formulas with defined names are calculated (`xlsx::names::Names`), after an edit and for
  display: a name that stands for cells with a fixed place in the workbook (`Inputs!$B$2`,
  `Inputs!$B$3:$B$9`, `Inputs!$A:$C`), for a part of a table (`Sales[Qty]`) or for one number, text or
  logical. A name of the formula's own sheet goes before one of the workbook. Setting or deleting a
  name calculates what reads it. A formula with any other name keeps its saved value: one with a
  relative reference, a formula, another name, several areas, whole rows, another file or `#REF!`, and
  one beside `:`.
- xlsx: a formula without a saved value that names a table of another sheet (`SUM(Sales[Qty])`) is
  calculated for display.
- xlsx, render-ts, vue: a formula cell can say that the value it shows may be out of date
  (`ViewSheet::is_outdated`, `DecodedTile::outdated`, `TileCell.amba.outdated`). The value stays; the
  grid marks it with the amber triangle of `computedMarks`, and `useSheetComputedNote` explains it. New texts for a host: `canvas_amba_outdated`,
  `canvas_amba_outdated_tip`. The tile format keeps its number: an older renderer shows the value
  without a mark. In a workbook that asks to be calculated when it is opened (`fullCalcOnLoad`, set
  by every edit), marked are the formulas the evaluator cannot calculate, the array formulas and data
  tables it leaves as saved, with all cells they fill, the formulas stored for one value where it is not
  certain what they take from a range, and those that read one of them, also through
  other sheets and when their own value was computed because the file has none. A formula that reads a
  sheet that cannot be read is marked too. Beyond 8 MB of other sheets cells stay without a mark.
- xlsx, vue: opening a sheet and scrolling do not wait for the marks that need other sheets.
  After `ViewWorkbook::marks_later` a sheet is given out without them; `marks_open` says that some may be
  missing, and `finish_marks` makes them, on a thread of the host. A session does this by itself: it
  sends `SessionEvent::SheetReady` once more, for a sheet that was whole already, when cells have other
  marks than before. `useSheetGrid` then loads the cells again and keeps the selection, the place and the
  text that is being typed. The crate and `amba-office-vue` belong together here: an older page ignores
  the second event and shows these marks only when it reads the sheet the next time.
- xlsx: an edit writes `ca="1"` ("to be calculated the next time") on each formula whose saved value it
  kept because the evaluator had no certain one, also where its text does not show it: a search that
  finds nothing, a calculation that ended before the formula. It is on the `<f>` of the cell itself, also in
  a shared formula, and goes with the first sure value. The view marks these cells as out of date in a
  workbook with `fullCalcOnLoad`. On volatile functions (`NOW`, `OFFSET`) it is neither written, removed
  nor read. The check of an edit's difference allows this attribute, and no other, on a formula that
  was calculated again.
- vue: the active cell's name for screen readers says when its value was computed, could not be, or
  may be out of date.
- evaluator: `format_formula_result` keeps 15 significant digits instead of 6 decimals, with an
  exponent below 0.0001 and from 1E+21 on.
- render: `PasteCell.raw` and `PasteBlockCell.raw`, the number a copied cell has. A host writes it as it
  is; `value` is what the cell shows. HTML gives it where it names the number (`x:num`,
  `data-sheets-value`).
- render: `editedInput`, and the `locale` option of `createCellEditor` and `useSheetEditor`: the decimal
  point of a number that is edited stays one in Vietnamese. `CellEditor.typedOver` says that the next
  input takes the place of the whole draft, `CellEditor.input` what a commit writes.
- render-ts: `wholeCalls`, the calls of a host with half emoji left out of every text in their
  arguments, for a host that builds its own editor or tools; `wholeText` and `wholeValue` do it for a
  text and for data, and `cutText` shortens a text without making a half.
- docx: `para_edit::ParaEdited::text`, the text of the paragraph as it was written; code that builds
  a `ParaEdited` itself has to give it. The caret of `edit_paragraph_text_at` and the place of
  `para_split::split_paragraph_typed` count in the text given, before anything is left out of it.
- `xlsx::sheets::clean_sheet_name`: a sheet name as the operations write it.
- `core_props::set_new_file_properties`: the title, author and program of a new file, in place of
  those of the template it is made from.
- `pptx::para_edit::ParaRefusal::from_code`: the refusal with a code, for a caller that only has the
  code.
- `xlsx::pivot`: refusals with a code of `schema/pivot-refusals.v1.json` and the values their
  sentence names, `PivotRefusal`. `PivotRefusal::read` gets it back from an error string, whose text
  stays as it was; `PivotInfo` and `PivotPanel` carry it and serialize it as `code` and `params`.
- docx: `docx_layout::LayoutOptions::lines` records the text lines of each page for an editor: where
  every drawn line stands, which characters are on it, its list label and looks, and every caret
  place. `PagedDocument::lines` has a `RecordedLines` for each page. Its `encoded` builds the lines as
  bytes (`LineBytes`) when they are asked for, `same_source` tells an unchanged page without
  building them, and `join_page` puts the bytes in front of a page's display list. Off by default;
  a layout without it is unchanged. Code that writes out all fields of `LayoutOptions` has to name
  the new one.
  A look says whether its letters are drawn as capitals (`caps`, `small_caps`): the lines count those
  of the file.
  Offsets count the composed text as an edit names it; a text box's lines say where the box cuts
  them, and `TextLine::gaps` marks a line with right-to-left text, which has places only at both
  ends of such text. The number of a footnote or an endnote has places before and after it only.
- docx: with `LayoutOptions::lines`, the offsets of fragments, pictures, breaks, tracked changes and
  comments have a second number beside them that counts like the lines: `text_range`, `text_at`,
  `text_breaks`, `text_start` and `text_end`. The first ones are unchanged; they count what the page
  shows.
- docx: `docx_layout::RecordedLines::turned` has the letters of text drawn from right to left, which
  the lines leave out: in the order they are drawn in, with their widths and offsets. A caret place
  between them has an exact offset; its x is an estimate.
- docx: `docx_layout::TypedBase` lays out the paragraph somebody types in, alone and before the
  file has the text: in the body, a table cell, a frame, a header, a footer, a text box or a note.
  `type_lines` answers new texts (Enter, joins and removed breaks too) with the text lines, the
  glyph runs, the caret, the box of composed characters and how far the text below moves.
  `TypedLines::exact` says that the pages of the written file have these lines; beside an object
  or with a page number they are laid out as the pages are now. `TypedLines::turned` has the letters
  drawn from right to left. What the edit refuses is refused with its reason, `TypedRefusal`. With
  `TypedAsk::expecting` a session answers only when the paragraphs read as the page has them.
- docx: `ParagraphFragment::keep_lines` and `keep_next`, whether the paragraph is kept on one page and on
  that of the next one, and `lone_lines`, whether it is without widow control; code that builds a `ParagraphFragment` itself has to give them.
- render: `decodeTextLines` and `splitPageWithLines` read these lines.
- `edit::edit_styles_bytes`: cell formats, copied formats and merges of up to 20,000 cells spliced
  into the text of an `.xlsx` sheet, without parsing or calculating the workbook. Bold on a few
  cells of a large file no longer takes as long as an edit of the whole file. The result is the one
  of `edit_xlsx_bytes`, checked by `gate_styles::verify_style_patch`; `Err` says why a batch is left
  to the engine. A session's `apply_ops` and `plan_and_apply` try it first.
- vue: list validation, spills and computed values for the sheet editor, in `amba-office-vue/sheet`:
  `useSheetValidation` with `SheetValidationList`, `useSheetSpill` with `SheetSpillOutline`,
  `useSheetComputedNote` with `ComputedValueChip`. A host answers `readValidationList`,
  `listAccepts` and `readSpills` of `SheetEditTransport`, all optional.
- vue: the format bar, freeze panes, column and row sizes, and the stats of a selection for the sheet
  editor, in `amba-office-vue/sheet`: `useSheetFormat` (with `sheetFormatControls`),
  `useSheetFreeze` (with `useSheetFrozenView`), `useSheetResize` and `useSheetStats`. A host answers
  `readCellFormat`, `previewNumberFormat`, `format`, `freeze`, `resize`, `resizeDefault` and
  `readSelectionStats` of `SheetEditTransport`, all optional: a tool without its calls is not shown.
  `SheetTextKey` and `sheetMessages` have their texts, so a full translation needs the new keys.
- pptx: `pptx_layout::SlideOptions::lines` records the text lines of each slide for an editor, in the bytes a
  page of a document has: `Slide::lines`, a `SlideLines`. Text that is turned or mirrored has none; its lines
  stay in `Slide::texts` as boxes. Off by default.
- pptx: a line of a drawn slide says how its characters look, `pptx_layout::SlideText::runs`: font,
  size, colour, shift, underline and strike-through. An empty placeholder has the look of text
  typed there, `SlidePlaceholder::look`. The display lists are unchanged.
- vue: sort, filter, replace, table design and the number check for the sheet editor, in
  `amba-office-vue/sheet`: `useSheetSort`, `useSheetFilter` (with `sheetFilterRules`),
  `useSheetSortFilter`, `useSheetReplace`, `useSheetTableDesign` (with `sheetTableItems`) and
  `useSheetNumberCheck` with `SheetNumberCheckBar`. A host answers `planSort`, `sort`,
  `readFilters`, `readFilterValues`, `filter`, `replaceFind`, `replace`, `numberCheck` and
  `acceptRecalculated` of `SheetEditTransport`, all optional: a tool without its calls is not
  shown. `SheetQuestions` lets a host ask with its own dialogs. `SheetTextKey` and `sheetMessages`
  have the texts, so a full translation needs the new keys.
- vue: drawings, charts, links, notes and pivot tables for the sheet editor, in
  `amba-office-vue/sheet`: `useSheetDrawings` (with `useSheetChartTools`, `useSheetDrawingLinkEdit`
  and `SheetDrawingLinkDialog`), `useSheetLinks`, `useSheetCellActions`, `useSheetPivot`,
  `useSheetPivotCreate` and `useSheetPivotFields`. A host answers `moveDrawing`, `deleteDrawing`,
  `setDrawingLink`, `editChart`, `readNotes`, `editNote`, `clearContents`, `listPivots`,
  `refreshPivot`, `createPivot`, `pivotPanel` and `editPivot` of `SheetEditTransport`, all optional: a
  tool without its calls is not shown. Web addresses are handed to the host, never opened.
  `SheetTextKey` and `sheetMessages` have the texts, so a full translation needs the new keys.
- vue: cleaning the file and the PDF dialog for the sheet editor, in `amba-office-vue/sheet`:
  `useSheetTidy` with `SheetTidyDialog` and `SheetTidyProgress`, `useSheetPdfExport` with
  `SheetPdfDialog`. A host answers `tidyInfo`, `tidy`, `printLayout`, `printPage`, `exportPdf` and
  `savePageSetup` of `SheetEditTransport`, all optional: a tool without its calls is not shown.
  `SheetTextKey` and `sheetMessages` have the texts, so a full translation needs the new keys.
  `installDocumentFonts` is in this entry too, for the preview's fonts.
- vue: `PasswordPrompt`, which asks for the password of a protected file and hands it to the host alone.
  Its texts are the `office_password_*` messages. New theme variable `--ao-dialog-shade`.
- vue: the loading icon of `PasswordPrompt` turns while the file is being opened; it stood still.
- render-ts: pivot refusals in the user's language. A refusal, a listed pivot and a panel may carry a
  `code` and `params` beside the host's text; `pivotRefusalText` words them, and the pivot tools do
  with their new option `refusalText`. `PIVOT_REFUSALS` has the codes, the same as the crate's
  `schema/pivot-refusals.v1.json`. Without a code, or with an unknown one, the host's text is shown.
- render-ts, vue: `createPivotFields` takes `fileMark`, and `useSheetPivotFields` gives it: a change
  of the field panel that waited (its pause, or held changes) while someone else changed the file is
  refused with `canvas_edit_conflict` and the panel is read again. Changes that were held stay in the
  panel, as far as their fields still exist, for the next update (`keepFields`).
- render-ts, vue: a change of the pivot field panel made while another tool's write was being saved
  was refused as a conflict, which also ended the undo steps. It waits for that write now (option
  `saving` of `createPivotFields`), and an undo pressed meanwhile waits for the change. A change
  refused because the file is read-only for now says so.
- vue: ⌘-click (Ctrl-click) where a linked picture or shape lies over a cell with a link opens the
  object's link, not the cell's under it. Over a cell without a link it selects the object, as before.
- render-ts, vue: a sort that changes nothing in the file says so (`canvas_sort_in_order`) and adds no
  undo step. A host answers such a sort with the file version it was sent. `SortNoticeKey`,
  `SheetTextKey` and `sheetMessages` have the new key, so a full translation needs it.
- vue: `PromptQuestion.placeholder`, a hint in the empty text box of `askPrompt`.
- vue: `ConfirmDialog` and `askConfirm`, a question with one, two or three answers.
- vue: `PromptDialog` and `askPrompt`, a question answered with a text and, if wanted, a check box.
  `ConfirmQuestion.destructive` starts the dialog of `askConfirm` on Cancel.
  `ConfirmQuestion.start` names the answer it starts on: the question of a warning rule starts on No,
  so Enter pressed twice after a value the rule warns about does not write it. Enter held down
  answers no `ConfirmDialog`.
- render-ts: optional fields of `paintFrame`'s `FrameInput`, each off when not set.
  `showFormulas`: formula view, cells with a formula show it left-aligned in place of their
  value. `computedMarks`: a corner triangle on the cells whose value the crate computed because
  the file stored none (`TileCell.amba`), blue when computed, amber when it could not be; the
  painter draws no text for it, a host that explains it brings its own. `drawing`: the selected
  picture, shape or chart, outlined with eight handles under the frozen-pane lines and the
  headers (also `paintSelectedDrawing`).
- render-ts: `autofitTextWidth(measure, font, text)` and `autofitRef(ref)`, the text width and
  the text for a column AutoFit that the painter never answers with `####`: the wider of
  Excel's layout and the screen's, with `_x` and `?` blanks at their characters' widths.
- render-ts: exports for hosts that drive the canvas themselves: `gridCellText`,
  `DEFAULT_TILE_STYLE`, the tile format's names and flags (`BORDER_STYLES`, `H_ALIGN`,
  `V_ALIGN`, `UNDERLINES`, `PATTERNS`, `CELL_*`, `TILE_FLAG_*`) and the types `TileGraphic`,
  `TileMerge`, `TilePattern`, `GridBox`, `GridRegion`, `GridContext`.
- vue: the canvas grid's controller, in an entry of its own, `amba-office-vue/sheet`:
  `useSheetGrid` (layout, tiles, scroll, zoom, paint loop), `useSheetZoom`, `useSheetWheel` and
  `delayedFlag`, behind the host ports `SheetGridPort` and `SheetZoomStore`. It needs
  `amba-office-render`, now a peer dependency; the main entry does not import it. The parts it is
  built on are new render-ts exports: `createTileClient`, `BudgetLru`, `estimateTileBytes`,
  `prefetchPlan`, `TileMotion`, `warmOrder`, `ScrollAccumulator`, `normalizeWheel`,
  `innerScrollTakes`, the zoom maths (`anchoredScroll`, `clientToView`, `viewToClient`,
  `wheelZoom`, `stepPct`, `clampPct`, `ZOOM_PRESETS`) and the `GridPerfSink` types.
- vue: the parts of a spreadsheet editor in `amba-office-vue/sheet`: `useSheetSelection`,
  `useSheetPointer`, `useSheetKeys`, `useSheetEditor`, `useSheetEditorView`,
  `useSheetFormulaPoint`, `useSheetFormulaHints`, `useSheetFormulaState`, `useSheetPaste`,
  `useSheetFillHandle`, `useSheetFind` (with `hostFindPages`), `useSheetTabs` (with
  `sheetTabsPort`), `useSheetHostPorts`, `useSheetOverlayBoxes`, `useSheetNotice` and
  `useSheetEditGuard`. The host supplies the writes (`SheetEditTransport`), the file's facts
  (`SheetFileInfo`), the search (`SheetSearchPort`), the grid's own copy (`SheetOwnCopyPort`) and
  the texts (`SheetTextKey`).
- vue: the assembled spreadsheet editor in `amba-office-vue/sheet`: `SheetEditor`, drawn from
  `useSheetShell` over one host port, `SheetShellPort`. A host plugs its own tools in with
  `attach(tools)` (`SheetTools`) and draws them in slots; without any, the grid opens, selects,
  edits, undoes, finds and changes sheets.
- vue: English texts for every `SheetTextKey` in `amba-office-vue/sheet`: `sheetMessages`, and
  `sheetText(key, params, messages)`, which fills the placeholders and falls back to them.
- vue: context menus. `ContextMenuList` draws one level with its flyout submenus, `ContextMenu` a
  whole menu at a point of the window, and `groupCellMenu` sorts a sheet's cell entries into
  submenus (`cellMenuLabels` in `amba-office-vue/sheet` names them).
- vue: `useSheetStructure` in `amba-office-vue/sheet`: insert and delete rows, columns and cells,
  with the menu entries, the keys, the notices and the port of `StructureDialog`.
- vue: texts for clearing cells, and `clearContents` in `SheetEditTransport`, for a host that adds
  `createCellActions` to its editor.
- render-ts, vue: for a host whose grid goes away with texts typed in it (`createCellEditor`,
  `useSheetEditor`): `leave(on)` keeps every text that is not written out of its cell and writes
  nothing over a change another writer made since the cell was opened, `owed()` lists the texts the
  file does not have, `forget()` gives them up. `createEditHistory` has `outsideChanges()` and the
  option `closed`.
- vue: `Icon` knows the icons that the menus of the sheet and of its tabs name.
- vue, render-ts: a write that lands on another sheet than the one shown, and its undo and redo, say
  so at the end of their notice ("Undone · on sheet Jan"), or alone when there is none. The view
  stays where it is. New: `canvas_on_sheet` in `SheetTextKey`, `noteSheet` and `noticeSheet` of
  `useSheetNotice`, `onWritten` of `createEditHistory`, and `EditStep.wide` for a step that is about
  the whole workbook.

### Changed

- **Breaking: render-ts: some calls of `notify` have new keys.** A host with a full table of texts, or a
  `notify` typed with the old keys, adds them:
  - `canvas_edit_conflict`: `AutoFilterNoticeKey`, `CellActionNoticeKey`, `CellFormatNoticeKey`,
    `DrawingNoticeKey`, `PasteNoticeKey`, `PivotCreateNoticeKey`, `PivotFieldsNoticeKey`, `ReplaceStatusKey`,
    `SortNoticeKey`, `StructureNoticeKey`, `TableEditNoticeKey`, `TidyNoticeKey`;
  - `canvas_edit_busy_notice`: `DrawingNoticeKey`, `FreezeNoticeKey`, `PivotCreateNoticeKey`,
    `PivotFieldsNoticeKey`, `PivotRefreshNoticeKey`;
  - `canvas_cells_moved`: `AutoFilterNoticeKey`, `CellActionNoticeKey`, `CellFormatNoticeKey`,
    `PivotCreateNoticeKey`, `SortNoticeKey`;
  - `canvas_notes_unread`: `CellActionNoticeKey`; `canvas_cut_dropped`: `PasteNoticeKey`;
    `canvas_sort_in_order`: `SortNoticeKey`.

  Before `const texts: Record<TidyNoticeKey, string> = { canvas_tidy_done: "…" }`, after the same with
  `canvas_edit_conflict: "…"`. Objects the package returns (`CellEditor`, `CellActions`, `EditHistory`,
  `PasteFlow`, `TableEdit`, `StructureEdit` and others) have new members: a test that builds one by hand
  adds them. New options are all optional.
- **Breaking: vue: `amba-office-render` is a peer dependency.** A host that has only the small controls
  installs it too: before `npm install amba-office-vue`, after `npm install amba-office-vue amba-office-render`.
- The session's `CellEdit`, `PasteCell` and `RawCell` are `#[non_exhaustive]` and begin with a constructor:
  `CellEdit::new(row, col, value)`, `PasteCell::new(row, col, value)`, `RawCell::new(row, col, value)`.
  Other fields are set afterwards.
- The session's `EditedCell` has a new field `previous_plain`. A host that undoes a write by
  typing `previous` back adds one line, `edit.plain = cell.previous_plain;`. Without it such a formula can
  become an array formula, as before. A test that builds an `EditedCell` adds `previous_plain: false`.
- docx: a list item in a document without a fitting list definition gets one with nine levels, in a new
  numbering part if there is none. Before, the edit was refused.
- docx: edits of a paragraph's text compose the characters of the file by the rule the text lines
  count with. It differs from the one before for a Hangul syllable written in three letters, for a
  letter with more marks than one character holds, and for characters that stand for two (some
  letters and vowel signs of Indic and Tibetan script). Their characters in the file now stay
  together: text typed beside them leaves them as they are, and they are deleted as a whole.
- A list rule offers up to 10,000 values (`MAX_LIST_ITEMS`), before 1,000, and `ValidationDropdown`
  draws only the rows in view.
- render-ts: a number that fits its cell by Excel's whole-pixel widths but not by the screen's
  (a high-density screen or a zoom) is drawn glyph by glyph on Excel's positions, inside the
  cell's padding, and its `*x` fill is left out. Before, it was drawn at the screen's widths and
  its start could be cut off. `GridViewer` draws such numbers a little differently; at one
  device pixel per CSS pixel nothing changes.
- render-ts: looking up the merges of a whole-column range stops at the last merge instead of
  walking to the last row; the answer is the same.
- render-ts: `beginCut` of the paste flow ends the cut before it when a cut is pressed and marks the
  cells once their copy is made; `markCut` marks nothing when the grid's own copy is not one of
  exactly these cells. The option `copying` lets a paste wait for a copy that is still being made.
  `clipboardGeneration` tells whether something else may have changed the clipboard.
- render-ts: `clipboardLacksCopy`, `clipboardTookCopy`, `clipboardTextWanted` and `ownCopyFor` keep a
  copy that the clipboard did not take usable for a paste in the grid. `gridWrite` leaves out only the
  write it starts; another write of the page while that one is not answered counts as a change.

### Fixed

- xlsx: a workbook in which a defined name was set or deleted always asks to be calculated on opening. It
  did only when a formula held the name itself, not when one reached it through another name, `LET` or
  `INDIRECT`.
- xlsx: after an edit of one cell a formula with a name of another sheet (`Inputs!Rate`) is calculated. It
  kept its old value when the name stood for the cell that was edited.
- xlsx: an empty cell that `IF` picks out of a range for an array is 0, as users report it of
  spreadsheets: `MIN(IF(A1:A9="x",B1:B9))` and `AVERAGE`, `COUNT` over it left such cells out.
  `IF(A1="x",B1:B9)`, with one test, still gives the range.
- xlsx: a typed formula that needs an array is stored as one also when it is not calculated here
  (`MEDIAN(IF(A1:A9>2,B1:B9))`), without a value. It was stored plain, and a spreadsheet took one row.
- evaluator: `stored_form` knows more formulas with one value: `AGGREGATE(14,6,B2:B9/(A2:A9="x"),1)` stays
  plain, `INDEX(B:B,SMALL(IF(A2:A9="x",ROW(A2:A9)),ROWS(A$1:A1)))` and `NPV(E1,B2:B9*C2:C9)` are arrays.
  They counted as formulas with several values.
- xlsx: a typed array formula in merged cells (`SUM(B2:B9*C2:C9)`, `FILTER`) is refused, with all such
  cells named, in place of a file a spreadsheet would not have made. One a file has already stays.
- xlsx: an array formula with one result keeps its saved value after an edit when the evaluator comes to
  an error that is not sure, such as the `#N/A` of `INDEX(D1:D9,MATCH(1,(A1:A9=2)*1,0))`. The error
  took the place of the value.
- xlsx: a number is saved in a cell that had a logical before (`=IF(A1=5,TRUE,A1)`).
- xlsx: a formula stored for one value takes from a range the cell of its own row or column, as a
  spreadsheet does: `=$A$2:$A$10*2` in row 5 calculates with A5. Formulas over it got the value of A2.
  Where it is not certain what a spreadsheet takes, the saved value stays, and so do those of the formulas
  that read it. `=SUM($A$2:$A$10*2)` counts as such a formula: files hold it with the total of the whole
  range. `=SUM(IF($E$1="plan",C2:C10,D2:D10))`, with a test of one cell, is calculated.
  The reason of such a cell in `RecalcStats::unresolved_cells` is `evaluator::UNSURE_RANGE`, which says what
  to write instead: `SUMPRODUCT` or an array formula.
- xlsx: only a formula that an operation gives becomes an array. One of the file that has no saved value is
  as plain as one with it, for display too, and sorted formulas and those filled into a new row of a list or a table keep
  the form of their source. They got `#SPILL!`.
- xlsx: `fill_table_column` marks the column as one of array formulas (`array="1"`) when its cells are.
- xlsx: a typed formula with such a range inside a function (`=SUM(A1:A9*2)`) is stored as an array of one
  cell, as `=A1:A9*2` is, and has the same value in a spreadsheet as here.
- xlsx: formulas over a table are calculated after `resize_table`. With the rows only the table part
  changed, so `=SUM(Sales[Qty])` kept its old total and the workbook was not marked for calculation.
- A name of a sheet in a formula (`Inputs!VAT_RATE`, `Inputs!VAT`) stays when columns or rows are inserted
  or deleted. A column inserted on `Inputs` made `Inputs!VAU_RATE` of it, which is no name.
- A bracket that belongs to the name of a table column (`Sales[Low '[]`) does not end or open a group when
  references move: the rest of the formula was left as it was, or a part of the name was moved like a cell.
- xlsx: a formula of an older file that has a range where one value is needed (`LEN(A1:A3)`) keeps its saved
  value on an edit elsewhere. It got `#SPILL!`, or filled the cells beside it.
- xlsx: a date text such as `2025-01-31` is a date in arithmetic and in `VALUE`, and `VALUE` of an empty
  cell is 0. Both had no value.
- pptx: the animations of a slide follow an edit. A deleted shape takes its own along, with what a click
  on it started; the answer names the other shapes that lose an effect so. Before, they stayed and named
  a shape that was not there, or the next new shape, which got the same id. A paragraph that is added, joined
  or removed no longer moves the animation to another one, and `set_text` keeps it at the paragraph with the
  same text. Animations with something the library does not know stay as they are, and the answer of the
  operation names it. `step_undo` brings back the animations of a shape with the shape, or says in
  `Undone::applied` that they did not come back.
- pptx: a slide with a film, or with a button to the next slide, can be edited. Such a link has an
  action and an empty `r:id`, which the check of an edit took for a missing relationship and refused;
  an agent's change of such a shape can be undone, too.
- markdown: a line that begins with a date (`15. 3. 2026`, `1. 10. 2026`) is text; it became lists inside
  each other, with other numbers or letters. The items of a list keep the numbers they have in the source
  (3, 5, 6) in place of counting on from the first; `1.` before every item still counts.
- markdown: stars that are no emphasis stay in the text: `10*20*30` was written as `102030`, `x**2 + y**2`
  lost its signs. Four or more `_` alone on a line are a line to fill in, not a rule; `___` still is one.
- markdown: cells of a table row beyond the header's columns are in the document and the PDF, below an
  empty heading; they were left out without a word. What a row has beyond 63 columns stands
  together in the last one.
- render, vue: the box of a cell's note showed the text typed for one cell on the cell it was opened on
  next, and Save wrote it there; opened after the link box it was empty, and Save deleted the note.
  Save, Reply and Resolve dropped what was typed in the box's other field.
- xlsx: a formula is calculated as a whole or not at all. Signs the evaluator did not know were left
  out, so after an edit `=A1%` was saved as 5 where A1 is 5, and `=OR(A1={1,2,3})` as TRUE. `%` after any
  operand and exponents (`1E-3`) are calculated now, in `SUMPRODUCT` `^` comes before `*`, and a
  formula with a sign that is not read (a list in braces except in `SUM({1,2,3})` and its like, `[`,
  `!=`), a text without its end, or a range where one value is needed has no value: the saved one stays.
  A conditional format with such a formula colours nothing.
- xlsx: `IFERROR`, `IFNA` and the `IS` functions have no value over an error that stands for something the
  evaluator does not read, such as `"1/2/2025"+1`: the fallback was saved over the value of the file.
- xlsx: a formula that reads cells filled by an array formula the evaluator does not know keeps its
  saved value. With `=TAKE(A1:A9,4)` in D1, `=SUM(D2:D4)` was saved as 0.
- xlsx: `CONCAT` over a range joins all its cells, row by row. It took only the numbers: after an edit
  `=CONCAT(A1:A3)` over texts was saved as an empty text.
- xlsx: `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `PRODUCT`, `AND` and `OR` skip a number stored as text in a range
  or a referenced cell, as a spreadsheet does: an edit saved another total than it shows. `A1+A2`, `A1*1`
  and a text typed as an argument, `SUM("5",A1)`, take the number out of it as before.
  `ExternalSheet::values` has no entry for a text any more.
- xlsx: formats inside a text (a red word) stay when the cell is copied or cut, and those of the
  characters that are not changed when it is edited or a part of it is replaced. `set_cells` takes the
  shared string to keep as `runs`; a text that is copied unchanged adds no string. Phonetic marks go
  with a copy; a changed text loses them, since they say how the old characters are read.
- render: in Vietnamese, `12345` is not accepted for a list item with the digits `12.345` in a text cell,
  and `1,5` typed over a write that is still under way is a number. `CellRef.was` is the cell of the file
  under such a write.
- xlsx: `validation_list_contains_in` accepts a text of a list also where a number of it shows the same.
- xlsx: `COUNTIF(S)`, `SUMIF(S)`, `AVERAGEIF(S)`, `MAXIFS` and `MINIFS` read a percentage (`">=50%"`) and a
  date with its year first (`">=2025-01-01"`) in a criterion. No number met one before, so an edit saved
  0. A criterion that is another number from region to region (`">=1/2/2025"`, `">$5"`, and `">1,5"`, which
  was read as 15) leaves the formula without a value over cells with numbers: the saved one stays.
- xlsx: in Vietnamese the editor text of a stored 12.345 was `12.345`, which typing reads as 12345: a
  copy, an edit and a replace wrote another number. `numfmt::edit_text`, and with it the editor text
  of a tile, now is `12.3450`, and `12.3450%` for a percentage. A find still sees `12.345`, and a
  replace in a decimal number keeps its point.
- xlsx: a replace in shown values reads the new text of a number by the signs of the display: `1.500`
  is 1500 in Vietnamese, `13,345` is 13.345. A part of it is replaced in the number of the cell: `40`
  for `4` in `1.234` is 12340, `2.` for `1.` in `1.234,57` keeps the digits not shown (2234.5678), and a
  date keeps its time. Where the result is not certain (the last digit of a rounded number, a unit of
  the format, a rounded percentage, an exponent, a fraction) the cell is `Outcome::Skipped`; it was
  stored as another number, or as text.
- xlsx: `ValidationList::values` has numbers as such an editor text, so that picking 12.345 writes it,
  and `validation_list_contains_in` compares numbers by their value: `12.3450` is in a list with
  12.345, `12.345` typed in Vietnamese is not. For a text cell the values are the plain digits.
- xlsx: a recalculation after an edit reads an error value in a cell (`#N/A` without a formula) as that
  error. It was read as an empty cell, so `ISNA` was saved as FALSE and a sum over it as a number.
  `COUNT`, `COUNTA`, `COUNTBLANK`, `COUNTIF(S)` and `SUMIF(S)` pass by an error value as they do in a
  spreadsheet; `COUNTIF(A:A,"#N/A")` counts it.
- xlsx: a formula whose value becomes an error is saved with it: `SUM(A1:A3)` stayed 6 when A1 became
  `=1/0`. Only an error a spreadsheet surely shows too is written, `SheetGrid::sure_error`: one that a
  cell has, a division by zero, and those taken over from them. For any other the saved value stays.
- numfmt: a time without a day in a date format has the time as editor text (`12:00:00`), not
  `00/01/1900 12:00:00`, which typed is no date.
- xlsx: `set_cells` writes an error value (`#N/A`) with `"error": true`.
- xlsx: a recalculation reads a date stored in ISO form (`t="d"`) as its number; it was read as an empty
  cell. A picture or a record in a cell, which is stored as an error with `vm`, leaves the formulas over
  it without a value, and a formula that gets a value of its own loses the `vm`.
- xlsx: the tile of a number in a text cell has its plain digits as editor text, by which an editor knows
  that what is typed there stays text.
- render: `listVerdict`, `listIndexOf` and `settleTruncated` take the locale and compare numbers by
  value too.
- numfmt: a typed percentage is the nearest number to what was typed; it was divided, and could be off
  in the last bit.
- pptx: text drawn in capitals (`cap="all"`) lost the letters of the file when it was edited with the
  text of `pptx_layout::SlideText`, which had the capitals. `text` has the letters of the file now,
  its offsets count them, and `SlideTextLook::capitals` tells what is drawn in capitals. The display
  lists are unchanged.
- pptx: text typed into speaker notes made all of them plain text: bold, links and fields were lost,
  and a line break became a paragraph. The op `set_notes` with one string, and so a session's
  `SlideObjectEdit::Notes`, writes only what the text changes now; paragraphs that are not changed
  stay as they are, and so do blank ones around the notes until blank lines are typed or removed
  there. `Deck::type_notes` does it for a caller of the engine. `set_notes` with a list of
  paragraphs replaces all notes as before.
- pptx: an edit of a paragraph's text that changes two places, such as a letter at its start and one
  at its end, wrote all text between them again in one format: bold was lost and a date or slide
  number became typed text. Only the changed places are written now.
- vue: half an emoji (a lone surrogate, as a paste of cut-off text may bring it) in a typed or pasted
  cell, a sheet name or the find box of `useSheetShell` was sent to the host as it was. A host that
  parses its calls as strict JSON refuses the whole call for it, so nothing of the write was saved. The
  half is left out now, in the check of a cell with a list too; whole emoji and all other characters
  are sent as they are.
- render-ts: a font name cut to 31 characters could end in half an emoji. It is cut before it.
- vue: a new sheet name was gone when the file did not take it, as after a change by someone else. The
  rename box closes only after a yes now: refused, the name stays and Enter sends it again, Esc gives
  it up, and nothing is sent by itself. When someone else changed the file, or the sheet is gone, the
  name belongs to no tab any more: the tab of that name may be another sheet. It can be copied, and a
  double-click on a tab gives it to that sheet. `SheetTabsPort.rename` answers `false` for a refusal;
  `holdName`, `fileKey` and `sheetsMark` (another value after someone else's change) are new and optional,
  and `heldName` of `useSheetTabs` has the name for a host that closes the file.
- A control character in text (U+0001, U+FFFE and the others XML 1.0 has no place for), as a paste
  may bring it, was written into notes, comments, tables, headers, links, charts, properties and
  cells, and other programs refused to open the file. No text is refused for one: it is left out
  wherever text is written into XML, in typed and replaced text, link addresses and sheet names
  too. U+000B and U+000C, the line and page break of other programs, become a line break where the
  text can have one, else a space. A cell of a sheet keeps such characters in the way of its format
  (`_x0001_`), and so does its copy; in an `.ods` they are left out. A file that already has one
  opens and can be edited; the parts an edit does not write keep their bytes.
- xlsx: a carriage return in a cell is written as `_x000D_`, so a cell copied with a Windows line
  end keeps it.
- The gates refuse a written part that holds such a character, as it is or by its number (`&#1;`),
  unless the part had one before. `verifier::wellformed::check` refuses it always.
- text: the time to shape a run of text grew with the square of its length. Its letters are looked
  up once now.
- docx: pictures, text boxes, frames and positioned tables anchored in a table cell were not drawn,
  so their text was missing from the page. They are drawn now, in the cell: its text keeps clear of
  them as in the body, the row grows to hold them, and their paragraphs have fragments and text
  lines. Documents without such an object are laid out as before.
- docx: a cell merged over several rows lost the end of its text when a page ended between those
  rows. Each of its lines is drawn once now; what does not fit reaches below the cell.
- text: a paragraph in Hebrew or another right-to-left script did not wrap, and ran off the page.
  Letters after such text in the same run were drawn in reverse order in a PDF or picture, and had no
  caret place of their own. Each letter has its own room now, and a page drawn by the crate shows
  right-to-left text from the right end of its part of the run, by the Unicode rules for text that
  reads left to right as a whole. Numbers keep their order (`2026-12-23`); after an Arabic letter
  the parts of a number written with `-` or `+` stand from right to left, as those rules say. A mark
  that opens or closes an embedded text ends what is turned, and turns no other letters. The runs of
  a line still follow each other from left to right. Text without such letters is unchanged.
- render-ts: a click, a selection and the text of a page follow right-to-left text whose glyphs stand
  where they are drawn: its places grow from left to right with the text, as those of its line do.
  `graphemePlaces` gives them, a room for every letter also where the canvas font is narrower than the
  engine's or has other glyphs.
- docx: the paragraphs in a positioned table of the body had no fragments and no text lines, so an
  editor could not find them. They have them now, also in a table inside such a table. So headings in
  such a table are in the outline of the document and of its PDF, and with the changes shown its
  changed lines have their bars. Nothing else in the display lists changes.
- vue: a copy or cut of cells that the clipboard refused, or never answered, said nothing, and a paste
  then wrote what the clipboard held before. The sheet pastes its own copy now, and a cut moves its
  cells, until something newer is on the clipboard; that other programs did not get the copy is said.
  When the window was left while the cells were still being read, a cut is a copy only, and a paste
  pressed before they are read writes nothing; both are said.
  More than 100,000 cells are not copied, and that is said with the limit.
- vue: a second copy or cut, or a change of sheet, while the cells of the first one were still being
  read could mark the wrong cells or copy those of the other sheet. The last one pressed counts, and
  a paste waits for it.
- vue: `useSheetHostPorts` takes `cut: { can, begin, end }` in place of `{ can, mark }`: the cells are
  marked as cut once the sheet has its own copy of them, before the clipboard answers. A host's texts
  need five more keys, `canvas_copy_too_big`, `canvas_copy_here_only`, `canvas_cut_copied_only`,
  `canvas_paste_copy_unfinished` and `office_kept_copy_failed`.
- docx: merging table cells kept only paragraphs with text of the cells that are taken in. A cell
  that held a picture, a note or comment reference, a formula, an empty content control or a
  tracked deletion lost it.
- render-ts, vue: a typed cell whose write is refused (another writer changed the file, it is busy, the
  write failed, the kind of file cannot hold it) was dropped with a notice, or opened again under the
  next keys. Its text waits in a bar under the grid, which leads back, copies or discards; no cell
  opens by itself, and selection and focus stay. It goes back into its cell unasked only when it was
  entered without a key that moves on, and the cell is still selected. Only Enter writes it, and not before a value another writer put into that cell was
  shown. A text that an input rule sent back goes into its cell, and is still written on leaving it.
  `SheetEditor` draws the bar by itself. A translation of `sheetMessages` needs ten new texts:
  `canvas_kept_open`, `canvas_kept_changed`, `canvas_kept_emptied`, `canvas_kept_waiting`,
  `canvas_kept_back`, `canvas_kept_copy`, `canvas_kept_discard`, `canvas_kept_moved`,
  `canvas_kept_lost` and `canvas_kept_place`. A host with its own view reads `kept` of the cell
  editor (`KeptText` has `id`, `original`, `waits` and `lost` now) and calls `bringBack`, `discard`
  and `setAside`; its `mayReplace` holds Enter back.
- render-ts, vue: Enter replaced another writer's value without a word when that had been read while
  the cell was typed. The bar shows it first now. Compared is what is written in the cell, not its
  result or format, and the session's own writes do not count. A typed or waiting text goes with its
  cell when rows or columns are moved, as long as the rows (or the columns) directly beside it read as
  before and are neither empty nor repeated. A line that ends before the cell does not count. Where
  those say nothing, the cell is known to have stayed when its own row reads as before and like no
  other, no row that can be told apart is elsewhere, and one such row stands above it and one below.
  What the other writer put into the cell's own column of such a row does not count, unless cells of
  that column may have moved.
  When only one row stands above the cell, as a header does, or only one below, that row may have been
  edited beside the column as long as it is still seen to be the same row.
  A row that changed places with another one is no longer taken for the same one when both hold the
  same in the typed column.
  The same with one more than 40 rows away: a row that reads otherwise beside the cell has to have kept
  something no other row holds, else the text asks.
  Otherwise, when something near the cell changed, the text is offered and not written. A host with its own grid calls `sheetRead` of the cell editor with
  the cells before and after each new version, and may answer `spillAnchor`; without them nothing
  changes for it. New: `EditHistory.versionSure`, `onRead` of `useSheetGrid`, `sameInput`.
- render-ts, vue: a text typed while another cell was being written was in the formula bar but not in
  its cell until its turn came. It is shown at once, through the `preview` of `createCellEditor`, and
  goes when it is refused. A formula shows its old value until it is written, as before. The text
  being written stays with its cell when another program moves the rows, or goes while its cell is not
  known; it stood in the old place until the answer. `EditHistory.write` takes the caller's preview.
- vue: the grid could show the cells of a newer file in the rows of an older layout, when the file
  changed between the two reads. `SheetSource.tile` gets the layout's `fileVersion` as a fourth, optional
  argument. When the file is another version by then, the host answers its cells marked
  (`xlsx::tile_codec::mark_other_version`, `FLAG_OTHER_VERSION`; `TILE_FLAG_OTHER_VERSION` in the
  renderer): the grid shows them, reads the layout again without a notice, and places no typed text
  by them (`grounded`). A host that ignores the argument works as before.
- vue: a grid that closed while its sheet was read went on asking the host for the cells.
- `xlsx::pivot`: a pivot with a field that groups another one, such as the years of a date, can be
  changed while that field keeps its grouping. Another grouping of it is refused with the code
  `group_field`. Before, both panicked.
- docx: the text of a paragraph in a frame (`PagedDocument::texts`) has the numbers of its footnote
  and endnote references, as the page and the texts of the other paragraphs do. It lacked them, so
  offsets after such a number did not fit that text.
- render-ts: an undo pressed while a write ran that turned out to change nothing (rows already in
  order, for example) took the step before it. It takes none now, as after a refused write.
- render-ts, vue: while a committed value was still being checked, the undo button took the step before
  that value, arrows and commands (⌘B, ⌘C, Alt+↓) were dropped, and in the formula bar every other
  key went into the value or was lost. They all belong to the next cell now, and undo is about the
  value being checked. Other edits are refused with the busy notice until the check has answered:
  `EditHistoryState.waiting` is true then. A second Enter or Tab counts as the next cell's key too,
  as after a pause; one held down waits for the check. `goesOn` is false for Esc, a modifier alone
  and a repeated Enter or Tab, and true for every other key. New: `EditHistory.asking`, the prop `checking` of `FormulaBar` (every key goes to
  the host) and `onBarKey` of `useSheetShell`.
- render-ts, vue: Alt+↓ pressed while the cell's list rule was still being read, right after the cell
  was selected, moved the selection instead of opening the list. It waits for the rule now. An
  open list stays open when a write of this session gives the file a new version. It closes when
  another writer changed the file, when cells were moved, or when the marked item is gone. New
  options of `createListValidation`: `fileMark` and `cellsMoved`, and `noList` (what Alt+↓ does when
  the cell turns out to have no rule).
- render-ts: a column width or row height that waited for the check of a typed value was sent
  together with that value, and one of the two was refused as a conflict. It goes after it now.
- render-ts: an undo pressed while a paste, a sort, a format, a size or a row insert was being saved
  took the step before it, and a redo put back an older one. Undo and redo now choose their step
  once no write is running or waiting and the last one has recorded its own. A writer records its
  step as soon as `EditHistory.send` answers, before it waits for anything else. An undo still
  waiting when the grid closes, or when the host calls `clearHistory` for another file, does nothing.
- render-ts, vue: an undo pressed while a paste was reading the clipboard, or while a new column width
  waited for another write, took the step before them. It waits for them now, and does nothing when
  the paste wrote nothing. New: `EditHistory.hold`, and the optional `hold` of `EditWriter`.
- render-ts: a clipboard that never answered would have stopped undo and every further paste. A hold
  ends by itself after `IDLE_WAIT_MS`. A paste gives up shortly before, says that the clipboard could
  not be read, and does not write an answer that comes later.
- render-ts, vue: a cut stayed when its own cells got other content: a value typed into them, a clear,
  a fill, a replace, a merge, or the undo of one. The next paste then moved the old content and
  emptied what was typed. The cut ends now, with its notice (`canvas_cut_dropped`); an edit elsewhere
  or a format alone does not end it. New: `EditStep.changes`, which a host that records steps of its
  own sets too, and the second argument of `cellsMoved`, the cells asked about. A replace of all
  counts as a change of every cell it searched.
- render-ts, vue: a table's header or total row turned on or off moves cells, and did not say so: a
  cut, an open dialog or the format painter kept the old place. Tables that are created, resized,
  filled, grown or turned into a range say which cells they changed (option `tables` of
  `createTableEdit`).
- render-ts: an open comment or link box wrote on the old place after rows, columns or cells were
  inserted, deleted or sorted, or such a step was undone. It now stays open with its text, says
  that the cells have moved, and writes nothing. `EditHistory.sheetNow` counts from `cellsMoved()`
  and answers null for a sheet whose cells moved; `names` of `createCellActions` takes the two.
- render-ts: after another writer changed the file, the second Save of an open comment or link box
  wrote on the old place. Every Save of that box is refused now, and its text stays to be copied.
- render-ts: the dialog for a new pivot table kept its range after its cells had moved. Its OK now
  makes no pivot table then, and says so (option `cellsMoved` of `createPivotCreate`).
- render-ts: an undo pressed while the table row that Tab asked for was refused took an earlier step.
- render-ts: Delete on a drawing within half a second after the arrow keys moved it, or moved another
  one, wrote that move afterwards, on whichever drawing then had its index. A move of the deleted
  drawing is dropped, one of another drawing is written first. Arrow keys on a second drawing no
  longer drop the first one's move.
- render-ts: an undo pressed within half a second after the arrow keys moved a drawing took the step
  before that move. It waits for the move and undoes it, when the `writer` given to
  `createDrawingEdit` has `hold`.
- vue: a refusal because a write is under way was silent while a warning showed. It takes the place of
  a warning now, not of an error (`showNotice` has a fourth argument for it). The format painter's
  and the drawings' refusals are shown as warnings: their `notify` has the argument `warn`.
- render-ts: an undo pressed while typed cells waited to be written took an earlier, good step when
  the last of them was refused. It now takes only a step written after the refused one, else
  nothing. A commit given to `queueCommit` may answer `"refused"` (new type `CommitResult`).
- render-ts, vue: an edit chosen while a write was being saved was dropped without a word: a second
  paste, a fill, the format painter, a sort, a row inserted, a sheet added and others. Each now says
  so once (`canvas_edit_busy_notice`); a held key does not repeat it (optional `repeat` on the
  keys). Typed cells and column widths still wait for their turn and are written.
- render-ts, vue: a cut, an open sort dialog, a filter's popover and the armed format painter kept
  pointing at the same place after rows, columns or cells were inserted, deleted, sorted or moved in
  the same session, or such a step was undone: a paste could then empty the wrong cells. They let go
  at that step, with a notice (`canvas_cut_dropped`, `canvas_cells_moved`). New: `EditStep.moves`,
  `EditHistory.cellsMoved`, the option `cellsMoved`, and `cellsChanged` on `createPasteFlow`,
  `createSortRange`, `createAutoFilter` and `createCellFormat`, which a host calls when cells moved
  (the Vue parts do). A full translation needs the two new texts.
- vue: the notice that a write is under way (`canvas_edit_busy_notice`) is shown once while actions are
  refused one after the other, and does not cover a warning or an error that is being read.
  `useSheetNotice` takes that text as `busy`.
- vue: the format painter let go of the mouse outside the grid wrote formats on the cells still
  selected, and stayed armed on another sheet with the first sheet's range. Only a press on the grid
  paints, and another sheet or file lets it go.
- render-ts, vue: comments, links, paste, fill, sizes, moved drawings, tables that grow with what is
  typed, table menus, new pivot tables and the tidy go to the sheet they were chosen on too. The
  boxes for insert and delete cells and for a custom number format act on what is selected at their
  OK, and close when another sheet is shown. An open comment or link box follows its sheet when that
  is renamed (option `names`). A host that passes the file's state (`fileMark`, in the package's Vue
  parts the editor's `outsideChanges`) also has these writes refused, with a notice, after someone
  else changed the file; without it only the sheet is kept. `notify` of fill, sizes and charts and
  `pinned` of `createChartEdit` are new. A table range typed with the name of another sheet is
  refused.
- vue, render-ts: a sort, a filter, a replace and the table commands that ask first write to the
  sheet they were chosen on, also when another sheet is shown before the question or dialog is
  answered. When another file is shown by then, or someone else changed the file, nothing is written
  and the notice `canvas_edit_conflict` says so. `createSortRange`, `createAutoFilter`,
  `createCellReplace` and `createTableEdit` take an optional `fileMark` for it.
- render-ts, vue: Delete with several ranges selected emptied one cell when the last range was a
  single cell. It now empties every range as one undo step, and is refused when any of them is part
  of a spill (`createSpillGuard`'s `clear.selections`).
- vue: a text committed just before the sheet editor closes still grows the Excel table beside it,
  and texts behind a conflict no longer wait for a reload that never comes.
- xlsx: a cut and paste that holds a whole spilled range moves the spill. Its results were written
  as constants at the new place and blocked their own formula (`#SPILL!`).
- render-ts, vue: an input method did not get the first letter typed on a selected cell, so a word
  whose first letter it changes came out wrong ("dd" stayed "dd"). The focused grid was no text
  field, and input methods work only in one. The cell editor's field now stays mounted, holds the
  grid's focus and becomes the editor when text arrives. For hosts: `document.activeElement` is
  that field, inside the scroller, instead of the scroller. New: `standbyKey`, `standbyIgnores`,
  `editorStandbyStyle`.
- render-ts, vue: text typed while the value before it was still being checked (`validate`) was
  lost. The next key, composition or press on another cell now leaves that check: the editor goes
  to the next cell, and the checked text is written, in turn, once it is allowed. Refused, failed
  or not answered within 30 seconds, it goes back into its cell. New on the cell editor:
  `leaveCheck`, `checkOf`; `goesOn` tells which keys leave a check. New on the list validation:
  `follow`; its alert is not shown over the next cell, and a rule that cannot be read in time
  keeps the text in its cell with a notice instead of waiting for ever.
- vue: a value committed just before the grid closes, and still being checked or waiting for the
  write before it, was dropped. It is now written, and a value the rule refuses still shows its
  alert.
- render-ts, vue: keys pressed while a cell was being saved were dropped. The next cell now opens
  at once and is written after the one before it, with its own undo step (Delete too). During a
  write that can move cells the editor stays closed and says so (`canvas_edit_busy_notice`). A
  text that waited and could not be written goes back into its cell. After a conflict no waiting
  text is written: another program may have moved its cell, so all of them come back one by one.
  New: `queueCommit`, `stopped`, `conflicts`, `layoutBehind`, `replaying`, `EditHistoryState.commits` and
  `EditHistoryState.waiting` (typed cells wait: refuse other edits) in `createEditHistory`; `file`,
  `select` and `notify` in `CellEditorOptions`; `reopenKept`, `dropKept` and
  `CellEditorState.kept` in `createCellEditor`.
- render-ts: an undo or redo pressed while another one was being written repeated that step and
  skipped the one before it. Each press now takes the next step.
- render-ts: quick writes no longer conflict with each other, or clear the undo steps, when the
  reload of an earlier one lands after a later one.
- render-ts: a field of the pivot field panel that groups another one (Years over Date), taken out and
  put back before the change was written, was sent without its grouping and refused with
  `group_field`. It keeps its saved grouping now.
- render-ts: in Chromium browsers a text run's letter spacing stayed on for the runs painted
  after it when the canvas state had just been saved, so their text drew too wide.

## [0.9.0] - 2026-12-21

Large sheets (styled blanks out to column XFD, a fast one-cell edit, find and filter on
sheets too big to edit whole), CSV / TSV and OpenDocument spreadsheets (.ods), drawing
hyperlinks, and AutoFilter fixes. Also Excel's widths for the `_x` and `?` blanks of number
formats. The crate and `amba-office-render` ship together: tiles of cells with such blanks
carry a new optional section that older `decodeTile` versions reject.

### Breaking

- `xlsx::replace::LookIn` (not `#[non_exhaustive]`) has a new variant `Both` (find only; a
  replace refuses it); exhaustive `match`es need an arm.
- `evaluator::SheetGrid` (not `#[non_exhaustive]`) has two new public fields, `hidden_rows`
  and `filtered_rows`; struct literals must add them (`..Default::default()` still works).
- `xls::Sheet` (not `#[non_exhaustive]`) has a new public field `default_row_custom`; struct
  literals must add it.
- Wire: a tile whose cells have `_x` or `?` blanks ends with a new section 10 (cell pads). A
  decoder older than this release (`amba-office-render` before 0.3.0) rejects such a tile, so
  upgrade the crate and `amba-office-render` together.

### Added

- `xlsx::drawing_link_edit::set_drawing_link(input, sheet, anchor, Option<&DrawingLink>)`:
  the owner's edit of a sheet drawing's link. It sets, replaces or removes the
  `a:hlinkClick` of a shape, picture, connector or group (`sheet_drawing_links` reads it
  back): an external URL is a `TargetMode="External"` hyperlink relationship of the drawing,
  an internal location (`'Sheet 2'!A1`, a defined name) one whose target is `#location`; an
  identical relationship is reused, one nothing names any more is removed, and the tooltip
  is set or removed. Charts and other graphic frames are refused. Errors are typed
  (`DrawingLinkError`, with `code()`: `workbook`, `no_object`, `not_linkable`, `bad_link`,
  `internal`). The edit checks that nothing but the object's link elements and the one added
  or dropped relationship changed, and declares no object scope, so the gate holds every
  chart and anchor unchanged. `DrawingLink` is now `Deserialize` (`place` is not read) and
  has `to_url`, `to_location` and `with_tooltip`. render-ts: `EditTransport.setDrawingLink`
  and `DrawingLinkInput`.
- Filter changes on a sheet too large to edit whole: `xlsx::filter_patch::edit_filter_fast`
  takes one `Op::SetAutoFilter` on a sheet's own AutoFilter (on, off, values, blanks,
  custom, top 10, dynamic, clear) and, when the sheet's XML is at least
  `FAST_FILTER_MIN_BYTES` or past the per-part cap, writes it by splicing the worksheet
  part as a stream: inflated, spliced and deflated (level 1, on several threads) in one
  pass, never whole in memory. Only the `<autoFilter>` element (written by the engine's own
  code, at its schema place) and the `hidden` flag of the rows the op hides or shows change;
  the sheet's `_xlnm._FilterDatabase` is kept right in the workbook part; every other part
  is copied raw. Smaller sheets return `Ok(None)` for the engine; a filter op the splice
  does not take (a table's own filter, a sheet it cannot read as a stream: a namespace
  prefix, rows without numbers or out of order) on a sheet past the cap is refused with
  `filter refused [too_large]`. `edit_filter_spliced` splices
  whatever the size. The result (`FilterEdited`, with a `FilterPatch` descriptor) is checked
  by the new scoped gate `gate_filter::verify_filter_patch`: only the sheet and the workbook
  part change, the sheet is byte-identical outside the filter element and the changed row
  flags (both parts read side by side as streams), the filter reads back as asked, the
  hidden rows are the op's, the filter name is right, the package opens in the viewer.
  900 × 16,379 styled blanks (about 300 MB of XML, 63 MB zipped): about 1.3 s for the
  edit and 0.9 s for the gate in a debug build, heap peaks of about 190 MB and 125 MB
  (`tests/filter_big.rs`).
- `ViewWorkbook::with_sheet_filter_patched(path, patch, held)`: after a filter splice the
  open view's parsed sheet is copied with the new filter and the rows' new hidden flags
  (heights fitted again) instead of being parsed again; it reads as a parse of the new file.
  `SheetRefresh::Reread` when it cannot be sure (sheet list or styles changed, capped view,
  no held sheet, held rows not as the splice found them).
- Saving a package allocates its output at about the original package's size up front
  instead of growing it from nothing, and a stream-deflated entry is copied from its
  compressed pieces without joining them.
- `xlsx::view::filter_plan`: the rows a sheet's filter lets through, worked out on the
  parsed `ViewSheet` (`filter_cell`, `sheet_evaluator`, `rows_to_change`, `hidden_rows`), and
  `plan_sheet_filter`, the `Op::SetAutoFilter` of a `SheetFilterChange` of the sheet's own
  filter with its rows to hide and show, for both write paths.
- `LookIn::Both` (JSON `"both"`): a find matches a cell when its shown text matches or, for a
  formula cell, when `=` and its formula matches; a cell matching both ways is listed once,
  so one search answers what a values search and a formulas search answer together. It is
  for find only: `xlsx::replace::scan` refuses it (`replace::BOTH_NOT_FOR_REPLACE`), and a
  find with `Both` and `FindOptions::for_replace` returns the new
  `preview::Error::InvalidOptions`. render-ts: `FindLookIn` (`ReplaceLookIn | "both"`) for
  `SpreadsheetFindOptions.lookIn`, and `"both"` in `GridFindOptions.lookIn`.
- `ViewWorkbook::with_sheet_cells_patched(path, patch, held)`: after a fast cell edit
  (`edit_cells_fast` + `verify_cell_patch`), the open view's parsed sheet is patched in memory
  from the `CellPatch` instead of being parsed again from the new file: values, recalculated
  caches, styles, runs of styled blanks, the used, value and shown ranges, the dimension and
  the edited rows' automatic heights read exactly as a fresh parse. When the patch cannot be
  sure (the sheet list, shared strings or styles changed other than by appending, the held
  sheet is not the edited file's, a capped view, no parsed sheet) the sheet is read again
  from the file, and `SheetRefresh::Reread` says why. One cell of a 150,000 × 8 sheet: see
  `tests_cells_patch::bench_edit_to_ready_150k_rows`. `CellPatch::new_rows` lists the rows the
  splice inserted.
- `ViewFinder::workbook_find_page` now stops while it reads a sheet that is not parsed yet:
  the cancel token and deadline are checked before the read and every 256 rows of it, a
  stopped read keeps nothing of the sheet, and the layout after a complete read is never cut
  short.
- Links on worksheet drawing objects: the `a:hlinkClick` of a shape, picture, connector,
  group (its own, else its first linked member's) or graphic frame, resolved through the
  drawing part's relationships. `xlsx::view::DrawingLink` (`url` for an external target, or
  `location` for one inside the workbook, with `place`, a `LinkPlace { sheet, cell }`, when the
  location is a cell or range reference or a defined name that names one; optional `tooltip`)
  and `ViewWorkbook::sheet_drawing_links(index)` (anchor index and link of each linked object).
  `preview::SheetDrawing::link`, and `link` in `Document::sheet_drawings_json` (absent without
  one). Quoted sheet names with `''` escapes are unquoted; a missing or hidden sheet is left
  to the host. Cell edits and `move_drawing` keep the link and its relationship.
- 3D look of a shape seen straight on (`a:sp3d` with an `orthographicFront` camera or none):
  the `contourW` / `a:contourClr` contour as a band around the outline (the shadow is cast by
  the shape grown by it), and a top bevel (`a:bevelT`) as a light band inside the edges facing
  the light rig and a darker one opposite. Other cameras, depth and materials stay undrawn.
- render-ts: drawing links. `SheetDrawingJson.link` / `GridChart.link` (`SheetDrawingLink`,
  `SheetLinkPlace`), `drawingLinkAt(geo, view, charts, x, y)`, `DrawingEdit.linkAt(x, y)`.
  `GridViewer` shows a pointer over a linked drawing, and a click without Ctrl/⌘ fires
  `drawinglink` (`{ link, drawing }`, `GridDrawingLinkDetail`) instead of selecting cells
  (option `drawingLinks`, default true). `createDrawingPointer` takes `onLink` and
  `followLinks`: a plain press on a linked object other than the selected one calls `onLink`
  instead of selecting it, Ctrl/⌘ + press selects it; `drawingCursor` answers `pointer` there.
  `DrawingPointerEvent` gains `ctrlKey` and `metaKey`.
- Delimited text (CSV, TSV): the new `delimited` module. `decode` reads the bytes the way a
  grid host does (UTF-8 BOM dropped, UTF-16 by its BOM, valid UTF-8 as is, else Windows-1258
  composed to NFC) and reports the `TextEncoding` and BOM found; `delimiter_for` /
  `detect_delimiter` pick tab for `.tsv`/`.tab`, else the most frequent of `,` `;` tab on the
  first line (comma on a tie), and a host may override it; `Records` reads RFC 4180 records
  (`\n`, `\r\n` or `\r`, fields trimmed, blank lines counted). `DelimitedView` shows a file
  in the canvas grid with the worksheet's `SheetLayout` and text tiles, a sparse record index
  (memory about the file size), and a head-first open (`DelimitedView::head`,
  `head_layout`). `ViewFinder::delimited_find_page` runs the shared find (pages, threads,
  cancel, deadline, look-in) over a view, and `DelimitedView::stats` gives the range stats
  JSON. `DelimitedDoc` sets cells and inserts or deletes rows and columns, then saves in the
  file's encoding, BOM, delimiter and line ending by splicing the untouched bytes (a one-cell
  edit parses one record); a character Windows-1258 cannot write is refused with
  `EditError::Unencodable`, and `SaveOptions::utf8_bom` writes UTF-8 instead. `Typing`
  (opt-in, off by default) reads numbers, percentages, booleans and dates with a locale's
  separators and date order (`Typing::vi`, `Typing::en_us`); a field the rules do not read
  exactly stays text. `to_xlsx` turns a view into an in-memory xlsx package and
  `sheet_to_csv` writes a worksheet's shown values as CSV or TSV (`CsvExport`).
- `.ods` saved in place: `edit::edit_ods_bytes` (and `edit_ods_with` for gate tests) runs
  the xlsx ops on the converted twin, checks it with the OOXML gate, then writes what the edit
  declared back into the original package (`ods::save`) and checks the result with
  `ods::verify_save`. Cells (values, formulas as OpenFormula with recomputed cached results,
  clears), formats (automatic cell and number styles, reused when the same one exists),
  merges, rows and columns inserted or deleted (references in formulas, named ranges,
  validations, conditional formats and print ranges shifted, lost ones `#REF!`), sheets added,
  renamed, moved and deleted, column widths, row heights, hidden rows, columns and sheets, and
  frozen panes (`settings.xml`). Repeated rows and cells are split only where an edit lands;
  every part other than `content.xml`, `settings.xml` and the manifest keeps its bytes, and
  `mimetype` stays first and stored. An op or formula the format cannot carry is refused
  before anything is written (`ods::check_ops`, `SaveError` codes `ods_edit_unsupported`,
  `ods_formula_unsupported`, `ods_style_unsupported`, `ods_structure_unsupported`). The gate
  checks the package, a ledger of what the converter does not read (notes, frames, objects,
  validations, conditional formats, database ranges, named ranges) and a round trip of every
  cell, merge, size, pane and name through `ods::convert`. `ods::convert` now reads a named
  range saved as `of:=#REF!`.
- `.ods` save speed: a batch of typed cells on one sheet runs on the twin by the cell splice
  and its scoped gate; the twin is read once for the save and the gate; the original
  package is read beside the conversion; the `.ods` gate converts the output again only
  for the sheets in scope (a sheet the edit did not touch is proven by its bytes: same
  `table:table` element, same view settings, styles only added) and runs its package and
  ledger checks beside the round trip. A one-cell edit of a 100,000 × 10 book saves in
  about 3.8 s instead of 9.3 s, peak memory below the previous one. `ods::SaveCheck::proven`
  lists the sheets proven by their bytes; `edit::EditedOds::timings` gives the phases.
- `.ods` chart ranges: row, column and sheet edits move the cell ranges inside embedded
  chart objects (`Object N/content.xml`: plot area, series values and labels, categories,
  error ranges) and the `draw:notify-on-update-of-ranges` of their frames; a range deleted
  whole becomes `#REF!`. The `.ods` gate checks each range against the original moved by the
  edit and refuses any other change to a chart object.
- `preview::Format::Csv` and `Format::Tsv`: `Document::open` reads a `.csv`, `.tsv` or `.tab`
  file (known by its name) as a one-sheet workbook, with the same limits and errors as other
  formats (thumbnail, `page_count`, `to_pdf`, find, stats).
- `xlsx::tile_text::encode_typed_text_tile` and `TextValue`: text tiles whose cells may carry
  a number or boolean beside the shown text.
- Find over an open workbook: `preview::ViewFinder` runs the search of
  `Document::sheet_find_page` and `Document::workbook_find_page` (same matches, threads,
  pages, cancel and deadline) on a `ViewWorkbook` / `ViewSheet` the host already holds, so a
  host that edits through the view needs no second `Document` while its find bar is open.
  `sheet_find_page(sheet, table, query, opts, from, limit, limits)` and
  `workbook_find_page(book, table, tabs, query, opts, from, limit, limits)` (`tabs`: the tab
  indexes to search, in order); runs of styled blank cells never match.
- `FindOptions::look_in` (`preview::LookIn`, the replace module's type): `Values` (the
  default, the shown text as before) or `Formulas`, where a formula cell matches on its
  formula with the leading `=` as the formula bar shows it, and any other cell on its shown
  text. `FindOptions::for_replace`: match exactly the cells `xlsx::replace::scan` lists for
  the same case, whole-cell and look-in choices (the stored input: text as stored, numbers as
  the editor shows them with `Formulas` and as shown with `Values`, booleans, formula cells
  only with `Formulas`; errors and empty cells never; case folded per character as replace
  folds), so a whole-workbook Find & Replace can list its cells on the fast path.
  `FindOptions` now reads and writes camelCase JSON (`caseSensitive`, `wholeCell`,
  `threads`, `lookIn`, `forReplace`, every field optional). One million rows × 20 numeric
  columns: see `large_bench` `large_find_bench`.
- render-ts: `createCellFind` takes a paged host search, `searchPage(query, from, signal)`
  (the crate's `sheet_find_page`, with `next` as the cursor): the first page shows at once,
  `total()` reads "N+" while pages are left, `next()` / `prev()` past the hits loaded fetch
  more (`prev()` from the first hit loads them all to wrap), `more()` fetches one page, and
  a new query, scope or `close()` aborts the page in flight. The one-shot `search` is
  unchanged. New types `FindPageAnswer`, `SpreadsheetFindOptions`, `SpreadsheetFindPage`,
  `SpreadsheetWorkbookFindPage`; `GridFindOptions.lookIn`.
- `xlsx::view::ViewSheet::held_cell_count()`: the cells a sheet holds in memory, where a run
  of empty cells of one style in a row counts once. `cell_count()` still counts every cell
  of the file. The preview's sheet cache and find budget on the held count. Test support:
  `corpus::styled_blanks_book(rows, cols)` (a sheet of styled empty cells out to the last
  columns) and its `styled_blanks_bench` in `large_bench`.
- Fast cell edits: `xlsx::cell_patch::edit_cells_fast(input, ops)` applies a batch of
  `set_cells` on one sheet by rewriting only the changed `<c>` elements and their rows in the
  sheet's bytes, recalculating only the formulas that depend on the written cells (with the
  same evaluator and the same results as a whole-sheet recalculation), appending to the
  shared strings and formats, and dropping the calculation chain when a formula is written,
  as `edit_xlsx_bytes` does. It returns a `FastEdited` (`bytes`, `scope`, `recalc`, `patch`:
  the spliced part, its text before and after, the written and recalculated cells, and the
  phase `timings`), or `None` for a batch it does not cover, which the caller hands to the
  engine: other ops, `style_from`, formulas with names, tables, `INDIRECT`/`OFFSET`,
  volatile functions, array formulas, data tables, dynamic arrays, shared-formula masters,
  formulas on other sheets that read this one, cycles through new formulas, and sheets over
  the part cap. `gate_cells::verify_cell_patch(orig, out, part, orig_xml, out_xml, ops,
  recalculated)` is its scoped gate, like `gate_sizes::verify_size_patch`: every other
  entry byte-identical or only appended to, the sheet unchanged outside the rows around the
  splice, each written cell holding what the ops ask, recalculated cells changed only in
  their cached value; it fills `GateReport::changed_cells` as the full gate does.
  `view::ViewWorkbook::with_sheet_cells_at(path, index)` keeps the other parsed sheets of an
  open view and reads the edited one again. One cell of a 200,000 × 8 sheet (69 MB of XML):
  about 1.4 s edit and gate instead of 16.9 s (dev profile).
- The spliced worksheet entry is compressed at level 1 on several threads.
- Find for large sheets: `preview::Document::sheet_find_page(sheet, query, opts, from, limit)`
  returns a `preview::FindPage` (`cells`, and `next`: the next match, where the following
  page starts), so a host shows the first hits before the whole sheet is searched.
  `workbook_find(query, opts)` (a `preview::WorkbookMatches` of `(sheet, row, col)` and
  `truncated`) and `workbook_find_page(query, opts, from, limit)` (a
  `preview::WorkbookFindPage`) search every visible sheet in order; a sheet read only for
  the find is kept only while it fits the cell budget beside the sheet in use.
  `FindOptions::threads` / `with_threads(n)`: worker threads (0, the default: one per core,
  at most 8). `sheet_find` keeps its signature and results; it is now several times faster
  (shared strings matched once per string, `General` numbers skipped when the query cannot
  appear in one, number formats and glyph widths cached, rows searched on worker threads),
  repeats the last answer at once, and stops within milliseconds on cancel.
- `preview::Document::sheet_stats(sheet, range)`: sum, count, numeric count, average, min and
  max of a range over the whole sheet as JSON, with render-ts `tileStats`'s rules (hidden
  and filtered rows and hidden columns left out, text numbers not summed). render-ts:
  `SpreadsheetRangeStats`, the JSON's type.
- `preview::Document::finish_prefetched_sheet_kept(step)`: `finish_prefetched_sheet` that
  reports what it took as a `preview::FinishedSheet` (`sheet`, `layout_taken`, and `kept`:
  whether the whole sheet fits in the document's cell budget). `finish_prefetched_sheet` is
  unchanged.
- Chart settings with each chart: `view::ChartSummary` (`title`, `type`, `legend`,
  `axisTitles {category, value}`, `series [{name, nameRef, categories, values}]`), each field
  in the vocabulary of the chart edit op that sets it (`set_chart_title`, `set_chart_type`,
  `set_chart_legend`, `set_axis_title`, `set_chart_series_range`); `type` is `other`
  (`view::OTHER_CHART_TYPE`) for a combo, 3-D, bubble, stock, surface or radar chart.
  `ViewWorkbook::chart_summary(sheet, anchor)` reads one, `sheet_charts_with_summaries` pairs
  each of `sheet_charts` with its summary in one pass; `ChartSummary::from_xml` reads a
  chart part. `preview::SheetDrawing` gains `anchor` (the index the chart edit ops take) and
  `chart` (the summary; `None` for pictures and shapes), and `sheet_drawings_json` writes
  both (`chart` only on charts). render-ts: `SheetChartSummary`, `SheetChartSeriesSummary`,
  and an optional `chart` on `SheetDrawingJson` and `GridChart`, kept by `decodeCharts`.
- render-ts, large sheets: tiles are decoded off the main thread. `GridViewer` decodes in a
  module worker (`tileWorker.js`, option `tileWorker`, default on where `Worker` exists,
  `tileWorkers` for more than one) into struct-of-arrays tiles whose buffers are transferred
  back; the main thread builds only the cells it paints. Decodes of blocks scrolled away are
  dropped from the queue. When the worker cannot be created (no `Worker`, a CSP without
  `worker-src 'self'`), fails to load, errors or does not start in 2 s, the viewer decodes on
  the main thread as before (`tileDecoding()` says which). New exports: `decodeTileSoA`,
  `decodeTileSoAData`, `TileSoA`, `isTileSoA`, `tileSoATransfer`, `TileDecodePool`,
  `runTileJob`, `defaultTileWorkerFactory` and their types. `decodeTile` is unchanged;
  `tileCellSource` and `findInTiles` also take struct-of-arrays tiles.
- render-ts: the grid's scroll spacer stops at `GRID_MAX_SCROLL_PX` (16M px) per axis;
  past it a scroll pixel stands for several content pixels (`ScrollScale`), so the last row
  of a 1,048,576-row sheet is reachable at any zoom and with tall rows. Both ends map
  exactly, and positions the viewer sets (`scrollToCell`, zoom, sheet switch) come back
  exact. `Axis.nextVisible`, `prevVisible` and `step` skip hidden runs at once instead of
  row by row.
- `preview::Document::sheet_notes(sheet)`: the notes (with their threaded comments: replies,
  time stamp, resolved) and hyperlinks of a visible worksheet as JSON in the render-ts
  `SpreadsheetSheetNotes` shape (`{comments, links}`, 0-based, `place` as `Sheet!B2`,
  `byAgent` false). Reads the whole sheet (hyperlinks follow the cells). `.xlsx`/`.xlsm`,
  and `.xlsb`/`.xls` through their converted package. `view::Hyperlink` gains `tooltip`.
- `ViewWorkbook::sheet_head(index, rows)`: the first rows of a worksheet (at least
  `HEAD_MIN_CELLS` cells), read without inflating the rest of the part, as a `SheetHead`
  whose `layout()` is a `HeadLayout` (`complete`, `rowsRead` and the `SheetLayout` fields in
  JSON, the partial-layout shape render-ts grids take); tiles of the head come from
  `SheetHead::sheet`. The docs give the pattern: head now, `sheet_at` on a worker thread,
  then the exact layout. A head no longer waits for a whole read of the same sheet running
  on another thread (also for `preview::Document`'s grid).
- Benches: `view::corpus::large_book(rows, cols, mode)` (feature `test-support`) writes a
  large one-sheet workbook in memory, streaming the sheet XML into the zip (modes
  `Numeric`, `SstHeavy`, `Mixed`, `Filtered`); `tests/large_bench.rs` (`#[ignore]`, sized by
  `AMBA_BENCH_ROWS`) reports first layout, first tile, full read and peak heap of the
  head-first and whole-sheet paths.
- render-ts: `createChartEdit` (`setTitle`, `setType`, `setSeriesRange`, `setLegend`,
  `setAxisTitle`, one undo step each) over the optional `EditTransport.editChart`, with
  `chartEditOp` giving the crate op the host runs and `CHART_TYPE_NAMES`.
- Charts: trendlines (`c:trendline`: linear, exponential, logarithmic, polynomial of
  order 2–6, power, moving average; `forward`, `backward`, `intercept`; the equation and
  R² labels) and error bars (`c:errBars`: fixed, percentage, standard deviation around the
  series' mean, standard error, custom `plus`/`minus`; plus, minus or both; end caps) on
  column, bar, line and area series of standard grouping and on scatter series (X and Y
  bars). `chart::Series` gains `trendlines` and `error_bars` (new `Trendline`,
  `TrendKind`, `ErrorBars`, `ErrorDir`, `ErrorEnds`, `ErrorAmount`); `chart::Fit` exposes
  the fits.
- Charts: logarithmic value axes (`c:scaling/c:logBase`, base 2 to 1000) on column, bar,
  line, area and scatter charts: the scale spans whole powers, one major step per power
  (a fixed major unit is a factor), labels and gridlines at the powers, minor ticks at the
  multiples, bars rising from the lowest power. `chart::Axis` gains `log_base`.
- Chart edit ops on a chart already on a sheet, named by `sheet` and `anchor` (the index of
  its anchor in the sheet's drawing, `SheetChart::anchor`): `set_chart_title { text|null }`,
  `set_chart_type { type }` (`column`, `bar`, `line`, `area`, each also `_stacked` or
  `_percent`, `pie`, `doughnut`, `scatter`; the series carry over and the axes follow),
  `set_chart_series_range { series, values, categories?, name? }` (A1 references,
  sheet-qualified or on the chart's sheet; caches filled from the stored cells),
  `set_chart_legend { position|null }` (`right`, `left`, `top`, `bottom`, `top_right`) and
  `set_axis_title { axis: category|value, text|null }`. Each keeps what it does not change
  (colours, labels, the title's run properties) and declares the sheet's charts changed.
  `.xls` and `.xlsb` refuse them. Activity: the `Chart` target gains `action` and `anchor`.
- render-ts: `paintDrawingSelection` paints a selected picture, shape or chart's outline
  and eight handles in every pane it crosses (frozen panes included), with the dashed box of
  a drag or nudge in progress; `drawingCursor` / `handleCursor` give the pointer cursor over
  an object or a handle; `viewPointOf` turns client points into view points at a grid zoom;
  `createDrawingPointer` forwards pointer and key events to `createDrawingEdit` (one owner
  edit and one undo step per gesture). `GridChart` carries `anchor` (the index a move or
  delete names, -1 when absent) and `to` from `sheet_drawings_json`.
- Op `set_table_options` (`Op::SetTableOptions { table, totals_row, banded_rows,
  banded_columns, first_column, last_column }`): Excel's Table Style Options. The totals row
  on adds a row under the data (the cells below move down when that row is taken) with
  "Total" in the first column and `SUBTOTAL(109,…)` (numbers) or `SUBTOTAL(103,…)` in the
  last, or the totals the columns had before; off clears its contents and keeps the columns'
  totals for next time. The style flags are the `tableStyleInfo` attributes.
- render-ts: `TableEdit.resize` / `canResize` over the optional `EditTransport.resizeTable`
  (op `resize_table`), one undo step.
- Op `convert_table_to_range` (`Op::ConvertTableToRange { table }`): Excel's Convert to
  Range. The table part, relationship, content type and `tablePart` go; cells keep their
  values and formats. Structured references to the table in cell formulas (any sheet),
  defined names and other tables' formulas become the absolute A1 references they read
  (`Sales[Qty]` → `$B$2:$B$4`, `[@Qty]` → `$B2`, `Data!` from other sheets), and a pivot
  cache built on the table reads its range. render-ts: `TableEdit.convertToRange` /
  `canConvertToRange` over the optional `EditTransport.convertTableToRange`.
- Op `create_table` (`Op::CreateTable { sheet, range, has_headers, name, style }`): Excel's
  Insert ▸ Table (Ctrl+T) over a selection. With `has_headers` (default) empty header cells
  become `ColumnN`, repeated ones get a number and numbers or formulas become their text,
  written into the cells; a one-row selection takes the empty row below. Without, a
  `Column1…` header row is inserted above the selection. Default name `TableN`, style
  `TableStyleMedium2`, with a filter. render-ts: `TableEdit.create` / `canCreate` over the
  optional `EditTransport.createTable`.
- `set_table_options` takes `header_row` (Excel's Header Row option): off clears the header
  cells, sets `headerRowCount="0"` and drops the filter buttons, the column names staying in
  the table so `Table[Col]` keeps reading the data; on writes the names back in the row above
  the data, moving the table's cells down one row when that row is taken or the table starts
  on row 1. render-ts: `TableStyleOptions.headerRow`.
- `LayoutTable.style_options` (`LayoutTableStyleOptions`; layout JSON `styleOptions`): the
  table's Table Style Options, left out without a `tableStyleInfo`.
- `amba-office-render` (render-ts): `TableEdit.setOptions` / `canSetOptions` over the optional
  `EditTransport.setTableOptions`, the `TableStyleOptions` type, and `SheetTable.styleOptions`.
- Op `expand_table` takes a pasted block as `cell` (an A1 range): a block starting just below
  a table (in its columns, no totals row) adds all its rows, one starting just right of it (in
  its rows) adds all its columns, as Excel's auto-expansion on paste.
- `amba-office-render` (render-ts): a paste next to a table grows it: `tableExpandForBlock`,
  `TableEdit.expandBlock` over the optional `EditTransport.expandTableRange`, and the paste
  flow's optional `tableExpandFor` option (its own undo step after the paste).
- `amba-office-render` (render-ts): formula completion of table names and `Table[` column
  names: the hint list's optional `tables` option; `HintTable`, `HintEntry`, `matchTables`,
  `matchNames`, `matchTableColumns`, `columnCompletionAt`, `ColumnCompletion`,
  `applyTableCompletion`, `applyColumnCompletion`, `escapeColumn`. `FormulaHintList.matches()`
  returns `HintEntry[]` (a `FnEntry` with an optional `kind`).
- `amba-office-render` (render-ts): `fillTableBound(tables, src, bound)` and the fill
  handle's optional `tables` option: a double-click on the fill handle inside an Excel table
  fills no further than the table's last data row (never into the totals row), as Excel.
- Op `fill_table_column` (`Op::FillTableColumn { table, cell, overwrite }`): Excel's
  calculated column. A formula typed into a data cell of a table column whose other data
  cells are empty fills the column (relative references moved row by row) and sets the
  column's `calculatedColumnFormula`; with values in the column it is refused unless
  `overwrite` (Excel's "Overwrite all cells in this column with this formula"). Another
  formula typed later into one cell stays an exception; the column keeps its formula.
- Ops `insert_table_rows` (`at`, `count`, `below`), `delete_table_rows` (`range`),
  `insert_table_columns` (`at`, `count`, `right`) and `delete_table_columns` (`range`,
  `allow_ref_errors`): Excel's table Insert / Delete menu. Only the table's columns (rows)
  shift; the ref, filter, totals row, calculated columns and structured references follow.
  Deleting every data row keeps one empty row; a table keeps at least one column.
- `amba-office-render` (render-ts): `tableColumnFillAt`, `TableEdit.fillColumn` /
  `canFillColumn` over the optional `EditTransport.fillTableColumn`, and the cell editor's
  optional `tableColumnFillAt` (runs after a formula commit as its own undo step; a column
  holding values is left alone without a notice). `tableMenuAt(tables, selection)` /
  `TableMenu`, and `TableEdit.insertRows` / `deleteRows` / `insertColumns` /
  `deleteColumns` / `canEditTableMenu` over the optional `EditTransport.insertTableRows`,
  `deleteTableRows`, `insertTableColumns`, `deleteTableColumns` (one undo step each).
- Tile format version for crate and renderer pairing: `xlsx::tile_codec::TILE_FORMAT_VERSION`
  (re-exported as `preview::TILE_FORMAT_VERSION`), bumped with every change of the tile or
  layout wire format, and `formatVersion` in `sheet_layout_json`. The AMBT header's
  `version` stays 1. `amba-office-render` (render-ts): `TILE_FORMAT_VERSION`,
  `RENDER_VERSION`, `TileFormatError` and `checkTileFormat`; `GridViewer` throws
  `TileFormatError` ("expects tile format N, got M: upgrade crate and render together") for
  a layout of another version, and accepts one without the field (an older crate), calling
  the new optional `onWarning` option once.
- `amba-office-render` (render-ts): `GridViewer`'s `fetchDrawings` gets the sheet the fetch
  is for as a second argument (`fetchDrawings(signal, sheetIndex)`), fixed when the viewer
  calls, so a fast sheet switch cannot answer with another sheet's drawings. One-argument
  hosts keep working.
- `FontUse` serialises and deserialises with serde (camelCase, with `face`, its index in the
  document's font library), and each `fonts` entry of `sheet_drawings_json` gains `face`: the
  entry deserialises into the `FontUse` that `font_data` takes, so a host no longer calls
  `sheet_drawings` a second time for its fonts. `SheetDrawingFont.face` in render-ts.
- Op `add_table_row` (`Op::AddTableRow`, the `#[non_exhaustive]` op enum): Tab on the last
  cell of an Excel table adds a data row (Excel's `ListRows.Add`). Without a totals row the
  table takes the empty row below it; otherwise the cells from its end down, in its columns,
  move down one row (the totals row with them). The new row takes the formats of the row
  above and the formulas of the calculated columns; the table's filter range follows.
- `amba-office-render` (render-ts): Tab on a table's last data cell adds a table row and
  moves to its first cell: `selectionKeyAction` takes the layout's tables (optional 5th
  argument) and returns `{ kind: "addTableRow", table, row, col }`; the cell editor's
  optional `tableRowAtTab` option does it after a Tab commit; `createTableEdit` writes it
  through the optional `EditTransport.addTableRow` (one undo step). Enter never adds a row.
- `amba-office-render` (render-ts): Ctrl+Space and ⇧Space, as in Excel. Inside a table
  Ctrl+Space selects the column's data, then the column with header and totals, then the
  sheet column; ⇧Space the table row, then the sheet row. Outside tables they select the
  selection's whole columns or rows. New `selectAxis`, `selectAxisRect`, `tableAxisRect`,
  `SelectAxis`; `selectionKeyAction` returns `{ kind: "selectAxis", axis }`; the standalone
  `GridViewer` handles both keys with its layout's tables.
- Op `expand_table` (`Op::ExpandTable { table, cell }`): Excel's auto-expansion ("Include
  new rows and columns in table"). A value in the row just below a table, in its columns,
  adds that row (formats above, calculated-column formulas; refused with a totals row); in the
  column just right of it, in its rows, adds that column, named by the typed header (a taken
  name gets a number, `Qty2`) or the first free `ColumnN`, written into the header cell, with
  the formats of the column to its left. The cell must hold a value.
- `amba-office-render` (render-ts): `tableExpandAt(tables, row, col)`,
  `TableEdit.expand` / `canExpand` over the optional `EditTransport.expandTable`, and the cell
  editor's optional `tableExpandAt` option: a value typed next to a table grows it after the
  write, as its own undo step (Excel's "Undo Table AutoExpansion").
- `LayoutTable::auto_filter` (the table shows its filter buttons) and
  `LayoutTable::filtered_cols` (sheet columns whose filter has a criterion), new fields of the
  `#[non_exhaustive]` struct; JSON `autoFilter` and `filteredCols` (left out when empty).
- `amba-office-render` (render-ts): `SheetTable.autoFilter?` / `filteredCols?`;
  `layoutTableFilters(tables)` and the optional `AutoFilterOptions.tables`: a table with
  `autoFilter` shows its ▾ buttons on its header row from the layout before the sheet's
  filters are read; its popover reads them first and works on the table's range.
- `.xls` and `.xlsb` saves write whole-column, whole-row and whole-sheet formats natively:
  column formats as COLINFO / BrtColInfo `ixfe`, row formats as ROW / BrtRowHdr `ixfe` with
  `fGhostDirty`, naming the cell formats the save already appends. Reopened, an empty cell of
  a formatted column or row shows that format. A whole-sheet format stops at IV in `.xls`, as
  Excel saves it; a column format past IV alone is still refused (`xls_edit_unsupported`).
- `.xls` and `.xlsb` saves write the sheet's default row height and column width
  (`set_default_size`): DEFAULTROWHEIGHT with `fUnsynced`, DEFCOLWIDTH and STANDARDWIDTH in
  `.xls`, BrtWsFmtInfo (`miyDefRwHeight`, `fUnsynced`, `dxGCol`, `cchDefColWidth`) in `.xlsb`;
  rows with an automatic height follow the new default.
- The `.xls` and `.xlsb` readers surface a user-set default row height (`fUnsynced`) as
  `customHeight` on `sheetFormatPr`, and the `.xlsb` reader the default column width
  (`dxGCol`) as `defaultColWidth`.
- The binary gates' round trip compares column and row formats and default sizes too.

- `numfmt::Formatted` has a new field `pads` (`Vec<numfmt::Pad>`; omitted on the wire when
  empty, defaults to empty when read), and `xlsx::tile_extras::TileExtras` a new field `pads`
  (`Vec<CellPads>`). Both structs are `#[non_exhaustive]` since 0.8.0.

- `numfmt::Pad { at, ch }` and `Formatted::pads`: each `_x` (as wide as `x`) and each `?`
  placeholder without a digit (as wide as `0`) is reported by char index; the text keeps a
  U+0020 there. `_(* "-"??_)` for 0 gives `" -   "` with pads `(`, `0`, `0`, `)`.
- `xlsx::tile_extras::CellPads`, `TileExtras::add_pads` and tile section 10.
- render-ts: `TileCell.pads` and `TilePad` (decoded from section 10); `padExtra`,
  `paddedWidth`, `validPads`, `shiftPads`; optional `pads` arguments of `fitsWidth` (now
  `w?: number, pads?`) and `expandFill`.

### Changed

- Sheets of styled empty cells (a template formatted out to column XFD) read in a fraction
  of the memory and time. The view's cell store keeps a run of empty cells of one style in
  a row once, and the parse reads empty `<c r s/>` cells without XML events. Tiles,
  `cell`, `cells_in` and `used_range` give the same cells as before. 900 × 16 379 cells,
  debug build: read 2980 → 1200 ms, held 42.3 → 0.2 MB; find and stats over it ~20–100×
  faster.
- `ViewSheet::shown_range`, and so `sheet_layout`'s extent: an empty cell whose style draws
  no longer stretches it when that style is the one its place has without a cell (the
  row's `customFormat` style, else the column's `<col style>`, else 0). `used_range` still
  counts every cell present, like Excel's.
- View reader: a parsed worksheet holds its cells in a compact columnar store (a kind byte,
  a 16-bit style, a column only for sparse rows, numbers and string ids in their own
  columns, formulas and rare values in side tables) instead of 32 bytes a cell. A 1M × 20
  numeric sheet holds 229 MB instead of 610 MB after a whole read (peak 239 MB instead of
  611 MB), at the same read time. `ViewSheet` results are unchanged.
- View reader: cheaper sheet loads with identical results. The parse gathers what the shown
  range needs (no second pass over the cells), automatic row heights look merges up through a
  row sweep instead of scanning every merge per cell and resolve line heights once per cell
  style, and the cell store is reserved from `<dimension>` (bounded by the part size, a head's
  rows and a cap) instead of doubling. Bench (1M × 20 numbers): peak heap of a whole read
  1024 → 610 MB; 200K × 20 with merges and wrapped text: whole read 3.2 → 2.1 s.
- `resize_table` is Excel's Resize Table: the new range must keep the header row (its first
  row) and overlap the old range, and is refused over another table (it was not checked),
  merged cells or a pivot table. Columns may now change: a new column is named by its
  header cell (made unique) or `ColumnN`; a dropped column's structured references become
  `#REF!`, and filter criteria and sort state over moved columns are cleared. A range with
  other columns was refused before.
- Tile format: a tile whose cells have `_x` or `?` blanks ends with section 10 (cell pads,
  see `xlsx::tile_extras`), after sections 7–9 (written with zero counts when empty). A
  decoder older than this release rejects such a tile (trailing bytes); tiles without blanks
  are byte-identical to before.

### Fixed

- `amba-office-render`: `registerFonts` registers each face under the bare family name.
  Some Chromium builds kept the quotes of a quoted name as part of the family, so the
  canvas font never matched and cells drew in a fallback font. A name the browser refuses
  bare is still tried quoted.

- Shape text (sheet drawings, slides, thumbnails, raster and PDF) now respects
  `a:bodyPr/@vertOverflow` and `@horzOverflow`: `clip` cuts the text at the inset text box
  on that axis (a clip rectangle in the display list), so a label larger than its shape no
  longer paints over the cells around it. `vertOverflow="ellipsis"` keeps the lines that fit
  whole (no ellipsis glyph is drawn); `horzOverflow="ellipsis"` reads as clip. The default
  (`overflow`) and `wrap` (square wraps at the inset width, `none` keeps one line) are
  unchanged.
- Sheet drawings: a one- or two-cell anchor's `colOff` wider than its column (or `rowOff`
  taller than its row) is clamped to the cell, as spreadsheet applications place it, so the
  corner ends at the next column's left edge (the next row's top) instead of further right
  (or down). Stacked copies anchored at offset 0 of the next cell now get the same box. An
  offset into a hidden column or row is zero. `SheetChart::from` / `to` report the clamped
  offsets, so the grid, render-ts, thumbnails and print share the box; a one-cell anchor
  keeps its `ext` from the clamped corner; absolute anchors and `a:xfrm` are not clamped.
- `ViewWorkbook::auto_filter` read the whole worksheet XML into one buffer under the 256 MB
  per-part cap, so a sheet of styled blanks out to the last column (900 × 16 379 cells, about
  280 MB of XML) failed the read: no filter state, no ▾ buttons, no funnel. The worksheet
  parse now keeps the sheet's own `<autoFilter>` (not a custom view's) as it streams past it
  (`ViewSheet::auto_filter()`), and `auto_filter` answers from the parsed sheet.
- `amba-office-render` `filterButtons`: with a geometry that has `regions` (a `SheetGeometry`
  does; `FilterGeometry.regions` is new and optional) only the columns in view are looked up,
  so a filter range out to XFD costs the columns on screen instead of 16 384 box lookups.
- `amba-office-vue` `AutoFilterLayer`: the ▾ button is a square about a default row high
  (16 view px, smaller in a shorter cell) at the header cell's bottom-right corner, as Excel
  and other spreadsheet apps draw it, instead of the cell's full height over a tall header's text. The
  popover stays under it.
- Raster soft shadows (`display::raster`, PNG output and thumbnails) blurred over about
  σ/√3 instead of σ = blur / 2: each of the three box passes took the whole Gaussian's
  variance. Shadows now fade over the same distance as on a canvas (`shadowBlur = blur`), so
  a sheet shape's or slide shape's `outerShdw` with `blurRad` 8.5 pt fades over about 8.5 pt
  past its offset, as ECMA-376's blur radius gives.
- `preview::Document::sheet_tile` on a sheet whose exact layout is kept but whose cells are
  not (a prefetched sheet past the document's cell budget, or one dropped since) reads the
  sheet's first rows down to the tile instead of the whole sheet, with what the whole read
  found after the cells (merges, hyperlinks, conditional formats and the range statistics
  of colour scales, data bars, icon sets, top/bottom, average and duplicate rules, computed
  values of formulas without a cached value) kept beside the layout: the tile is
  byte-identical to the whole sheet's. On a three-sheet book with a sheet of over a million
  cells, its first tile after a prefetch takes 67 ms instead of 375 ms (debug build). A
  sheet whose conditional formats evaluate formulas, or whose kept tail would pass 16 MB,
  is still read in full for its tiles. A prefetched sheet that does not fit
  in the budget now drops the least recently used other kept sheets when it fits beside the
  sheet in use, which is never dropped.

- `add_table` (and `create_table`) refuses a range holding merged cells or overlapping a
  pivot table, as Excel does, instead of writing a table Excel repairs.
- `create_pivot` from a range that is exactly an Excel table's header and data rows (no
  totals row) uses the table as its source (`<worksheetSource name="Sales"/>`), as Excel's
  Insert ▸ PivotTable from a table does, so a refresh reads the rows the table gained.
- `sort_range` inside an Excel table sorts like Excel: a range with the table's columns sorts
  only its data rows (the header row stays even without `header`, the totals row never
  moves), rows hidden by the table's own filter stay in place, and a sort of the whole data
  body writes the table's `<sortState>` (after its `<autoFilter>`).
- A table row added by Tab, auto-expansion or the table menu takes the calculated column's
  formula moved to its row (A1 references in a calculated formula were copied unmoved).
- A table's totals row computes: the evaluator knows `SUBTOTAL` (function numbers 1–11 and
  101–111; 101–111 skip hidden rows, and SUBTOTAL/AGGREGATE cells inside the ranges are not
  counted twice), so `SUBTOTAL(109,[Giá trị])` gets its value after an edit, after
  `add_table_row` and `expand_table`, from `recalc_package`, and in the viewer when the file
  has no cached value (it kept its cached 0 before).
- `SUBTOTAL` skips the rows a filter hides, as in Excel: function numbers 1–11 skip them but
  count rows hidden by hand, 101–111 skip both. A hidden row inside the data rows of a sheet
  AutoFilter or of a table filter with at least one filtered column counts as filtered (new
  `SheetGrid::filtered_rows`, additive), in the recalculation and in the viewer.
  `set_auto_filter` on a table now always recomputes the sheet, so its totals follow the
  filter even when no row is hidden or shown.
- Structured references `Table1[#Totals]`, `Table1[#Headers]`, `Table1[#All]` and the pairs
  `[#Headers],[#Data]` / `[#Data],[#Totals]` evaluate (they kept their cached value before);
  every form also works with non-ASCII column names and `'` escapes, and the viewer resolves
  them for formulas the file left without a cached value (they showed `#AMBA?`).
- The viewer shows a this-row reference in Excel's short form: `[[#This Row],Số]*2` and
  `Sales[[#This Row],[Số]]*2` read `[@Số]*2` in the table's own cells, `Sales[@Số]`
  elsewhere. A formula the engine writes stores `[@Số]` as Excel's file form,
  `Sales[[#This Row],[Số]]`, qualified with the table holding the cell; formula text read
  from the file is kept as written.
- Grid: an accounting cell lays its blanks out at their characters' widths as Excel does:
  the zero `" -   "` is 26 px wide in Calibri 11 at 100 % (was 16) with its dash 18 px left of
  the padding, and a positive number ends one `)` width before it. `####`, the `*x` fill,
  shrink, overflow and alignment use the padded width; the blanks draw nothing.


## [0.8.0] - 2026-12-19

First npm releases: `amba-office-render` 0.2.0 (the canvas viewer plus headless spreadsheet
editing building blocks) and `amba-office-vue` 0.1.0 (Vue 3 views for the format bar, formula
bar, sheet tabs, find and replace, AutoFilter and sort, and small grid controls). The crate
adds Excel's Insert / Delete Cells with shift, whole-row and whole-column formats, structured
references in recalculation, Excel parity of list validation and default row height / column
width, and refuses binary edits a saved `.xls`, `.xlsb` or `.ppt` would not carry.

### Breaking

- `ValidationList` (not `#[non_exhaustive]`) has a new public field `arrow_hidden`
  (`arrowHidden` on the wire); struct literals and exhaustive patterns must add it.
- `verifier::refs::RefEdit` (not `#[non_exhaustive]`) has a new variant `ShiftCells`;
  exhaustive `match`es need an arm.
- `verifier::model_xlsx::Anchor` (not `#[non_exhaustive]`) has a new public field `fixed`;
  struct literals must add it (`..Default::default()` still works).
- `numfmt::Formatted` and `xlsx::tile_extras::TileExtras` are now `#[non_exhaustive]`, so later
  fields can be added without a breaking release; build them with the crate's functions (or
  `TileExtras::default()`), not struct literals.
- Behaviour: `ViewWorkbook::validation_list(_in)` now also returns list rules whose in-cell
  arrow is hidden (`showDropDown="1"`); hosts that show a ▾ for every returned rule must check
  `arrow_hidden`.
- Behaviour: the recalculation after an edit caches `#REF!` as an error (`t="e"`) for a formula
  that evaluates to it, instead of keeping its old cached value.
- `amba-office-render`: the package exports only its entry point; deep `amba-office-render/src/*`
  imports are gone (`exports["./src/*"]` dropped).
- `amba-office-render`, for code that followed the main branch since 0.7.2 (these APIs are new
  in this release): the structure dialog's `setDialogAxis` is replaced by `setDialogChoice`
  (state `{ action, choice }`, `confirm` takes a `StructureChoice`); `FILL_DOUBLE_CLICK_ROWS`
  is removed (the fill handle's double-click scans to the used range, `fillDownEnd`);
  `selectionKeyAction` returns `{ kind: "selectAll" }` for Ctrl/Cmd+A instead of a
  `selectRect` of the used range.

### Added

- Op `set_default_size` (`Op::SetDefaultSize`, the `#[non_exhaustive]` op enum): the sheet's
  default row height (`sheetFormatPr defaultRowHeight` with `customHeight="1"`) and/or default
  column width (`defaultColWidth`), as Excel writes when the whole sheet is selected and a
  row or column border is dragged; rows drop their own heights and columns with a width take
  the new one, hidden ones stay hidden. `.xls` and `.xlsb` saves refuse it
  (`xls_edit_unsupported` / `xlsb_edit_unsupported`) until their writers carry it.
- `amba-office-render` (render-ts): with the whole sheet selected, a row or column border drag
  calls the optional `EditTransport.resizeDefault(sheet, { rowHeight? | colWidth? }, base)`
  (types `SpreadsheetDefaultSize`, `SpreadsheetDefaultSizeResult`), painted through the
  optional `ResizeGrid.previewDefault`, one undo step; hosts without it keep the old writes.
- The Excel tables (ListObjects) of a sheet in its grid layout: `LayoutTable` (name, range,
  header and totals rows, column names, `data_range`), read with the sheet
  (`ViewSheet::tables`), as `GridLayout::tables` and as `tables` in
  `Document::sheet_layout_json`. Old readers of the JSON ignore the new field.
- `amba-office-render` (render-ts): Ctrl/Cmd+A inside an Excel table takes Excel's steps:
  in the data rows the data, then the whole table (header and totals included), then the
  sheet; on the header or totals row the table, then the sheet. `selectAll` and
  `selectAllRect` take the layout's tables as an optional last argument (`tables?`); new
  `tableSelectAllRect`, `tableDataRect` and the `SelectAllTable` type; `SheetLayoutJson.tables`
  (`SheetTable`). `GridViewer` reads them from its layout.
- Deleting every row (`delete_rows` from 1, 1,048,576 rows) or every column (`delete_cols`
  from A, 16,384 columns) of a sheet empties it as one edit, the way Excel's Delete on a
  whole-sheet selection does: cells, merges, rules, notes, hyperlinks, tables, drawings
  anchored to cells and every row and column format and size go, in time that follows the
  sheet's content; references to its cells become `#REF!` (refused unless
  `allow_ref_errors`). `.xls` saves it; `.xlsb` refuses it where its structure save does.
- `amba-office-render` (render-ts): on a whole-sheet selection the structure menu greys out its
  inserts (`StructureMenuEntry.disabled`), ⌘⇧= does nothing, Insert… does not open
  (`sheetInsertAllowed`), and Delete sends one `delete` of every row.
- Whole-column, whole-row and whole-sheet formats stored the way Excel stores them:
  `set_format`, `set_cell_xf` and `copy_format` on a range that spans every row (`B:B`,
  `B1:B1048576`), every column (`3:3`, `A3:XFD3`) or the sheet write column styles
  (`<col style>`) and row styles (`<row s customFormat="1">`) and merge the change into the
  cells that exist, in O(columns + rows + existing cells); cells typed there later take the
  format. A new `Obj::AxisFormats` scope declares it; `.xls` and `.xlsb` saves refuse it
  (`xls_edit_unsupported` / `xlsb_edit_unsupported`) until their writers carry column and
  row styles. More than 200,000 whole rows at once are refused with a reason.
- `amba-office-render` (render-ts): headless editing building blocks, now maintained here:
  `caretAction`/`CARET_KEYS` (editor caret keys), `editorRect`/`editorTextWidth` (editor
  box while typing), the grid's text layout and cell fit (`fontFor`, `wrapLines`,
  `overflowSpan`, `fitCellWidth`, `neededWidth`, ...) and `setFontRequester`, a host hook
  called with each new CSS font for lazily loaded faces.
- `amba-office-render` (render-ts): clipboard and paste building blocks, now maintained here:
  `blockFromClipboard`/`blockFromHtml`/`blockFromTsv` (Excel, Google Sheets, Numbers and
  ONLYOFFICE HTML or TSV as a block of cells with formats and merges), `gridHtml` (the grid's
  copy as an HTML table), the grid's own-copy tracking (`markGridCopy`, `gridWrite`,
  `gridCopyIsCurrent`), paste placement (`planPaste`, `sourceFromCopy`, `rememberCopy`,
  `recallCopy`), `inputOf` (a cell's editor text) and the paste wire types (`PasteStyle`,
  `SpreadsheetPasteCell`, `SpreadsheetArea`, `PasteBorderLine`).
- `amba-office-render` (render-ts): formula editing building blocks, now maintained here:
  `FUNCTION_CATALOG`/`findFunction`/`describeFunction` (every function the evaluator computes,
  with arguments and en/vi descriptions, checked against the evaluator's sources), name
  completion and argument hints (`completionAt`, `matchFunctions`, `applyCompletion`,
  `argContext`, `signatureParts`), and references in a draft (`findRefs`, `colorRuns`,
  `canInsertRef`, `refText`, `cycleAbsolute` for F4, `closeFormula`).
- `amba-office-render` (render-ts): a headless selection model, now maintained here: plain
  state and pure functions for the active cell, ranges and ⌘-click ranges (`selectCell`,
  `selectRect`, `addRect`, `toggleCell`, `moveSelection`), moves over hidden rows/columns and
  merges, Excel's Ctrl+arrow data edge (`dataEdge`, with the cell reader passed in) and
  `selectionKeyAction` for the navigation keys; selection stats from the loaded tiles
  (`tileStats`, `statText`) and the selection as a cell target and TSV (`placeOf`,
  `selectionTsv`, `multiCopyBlock`).
- `amba-office-render` (render-ts): a headless edit history, now maintained here: an
  `EditTransport` interface for the host's write commands (cell writes and owner-edit reverts,
  with the wire types), and `createEditHistory` for the file version a write is based on (an
  outside write clears the history), the refusal outcomes (conflict, busy, binary save codes,
  `package_too_large`) and the undo/redo steps (cell inputs, resizes and custom replays,
  `UNDO_LIMIT`, undo during a save waits for it).
- `amba-office-render` (render-ts): a headless cell editor session, now maintained here:
  `createCellEditor` over an `EditHistory` (open on the active cell, the draft, Excel's enter
  and edit modes, F2, Esc, Enter/Tab moves, line breaks, IME, a host key hook, commit with no
  write when unchanged, host validation, the undo step reverting the write's revision), and the
  binary save refusal codes (`BINARY_SAVE_REFUSALS`, `binarySaveRefusal`, `isBinarySaveRefusal`).
- `amba-office-render` (render-ts): headless formula point mode and function hint list, now
  maintained here: `createFormulaPoint` (a click, drag or arrow inserts a reference, Shift
  extends, another sheet's reference is quoted, F4 cycles `$`, ⌘/Ctrl+click adds one after a
  separator, the session survives a sheet switch only while pointing) with `refBoxes` for the
  coloured boxes, and `createFormulaHintList` (↑/↓, Tab/Enter insert `NAME(`, Esc closes the
  list for this draft) with `hintMatches`, `hintListOpen`, `hintItems` and `argumentHint`.
- `amba-office-render` (render-ts): headless paste and fill, now maintained here:
  `createPasteFlow` (the paste key waiting for the native event, values only, the grid's own
  copy from memory, the clipboard read through the host, one write and one undo step, cut and
  move with its refusals; `readClipboardApi`, `cutRefusalKey`), `createFillHandle` (drag
  direction, the far value's preview, Ctrl/⌥ toggling at once, double-click down the data, one
  undo step; `fillHandleBox`, `fillPreviewBoxes`, `fillTipAt`, `fillTarget`) and the optimistic
  cell overlay (`createCellOverlay`, `optimisticCell`). `EditTransport` gains optional `paste`,
  `fill`, `previewFill` and `putCells` with their wire types (`PasteTransport`,
  `FillTransport`).
- `amba-office-render` (render-ts): headless column/row resize and row/column structure edits,
  now maintained here: `createResizeFlow` (the cursor over a header boundary, the drag with its
  guide and size label, double-click AutoFit, whole selected columns or rows together, hiding at
  0 and showing a hidden one again, sizes painted before the write lands, resizes during another
  write joined into the next one, one undo step per write; `replay` for the history's
  `replayResize`), the pure rules (`boundaryAt`, `dragSize`, `colChars`, `storedColWidth`,
  `rowPoints`, `resizeTargets`, `autofitColPx`, `withSizes`, `resizeGuide`) and
  `createStructureEdit` (insert and delete whole rows or columns from the menu or ⌘⇧= / ⌘-, the
  "entire row or column" dialog, one undo step; `wholeOf`, `changeFor`, `structureMenu`,
  `structureKeyAction`). `EditTransport` gains optional `resize` and `changeStructure` with
  their wire types (`ResizeTransport`, `StructureTransport`).
- `amba-office-render` (render-ts): headless cell actions, now maintained here:
  `createCellActions` (clear contents of every selected range, the note on a cell with its
  thread, replies, resolve and reopen, cell links to a web address or a place, ⌘/Ctrl-click
  follow, ⌘K and Delete, menu entries as label keys, binary refusals, one undo step per
  write), `noteCorners`/`notePopover`, the link parsing (`linkFromInput`, `parseLocation`,
  `inputFromLink`) and `binaryEditOff`. `EditTransport` gains optional `readNotes`,
  `editNote` and `clearContents` with their wire types (`CellActionsTransport`,
  `SpreadsheetNoteEdit`, `SpreadsheetCellComment`, `SpreadsheetCellLink`,
  `SpreadsheetSheetNotes`).
- `amba-office-render` (render-ts): headless sort and AutoFilter, now maintained here:
  `createSortRange` (the planned block, A→Z / Z→A by the active column with the grid busy while
  it plans, the "Sort…" dialog, refusal reasons, one undo step per sort), `createAutoFilter`
  (the sheet's and Excel tables' filters, the toggle and its notice, Ctrl+Shift+L, the ▾
  buttons, the column popover with its values and ticks, values, rules, clear and sort, one undo
  step per change), the pure rules (`sortFilterRefusalKey`, `activeFilters`, `filterTarget`,
  `filterButtons`, `filterChecks`) and the number and date rule form (`filterRuleDraft`,
  `filterRuleOf`, `dateToSerial`, `serialToDate`). `EditTransport` gains optional `planSort`,
  `sort`, `readFilters`, `readFilterValues` and `filter` with their wire types
  (`SortTransport`, `AutoFilterTransport`).
- `amba-office-render` (render-ts): headless edit-op glue and list validation, now maintained
  here: `createEditOps` (routes ⌘V / ⌘⇧V, ⌘⇧= / ⌘-, ⌘B / I / U, ⌘⇧! # $ % and Esc to the paste
  flow, structure edits and format bar a host supplies, and builds the paste and format menu
  entries), the pure rules (`editOpsKeyAction`, `formatKeyAction`, `editOpsShortcut`, `canCut`),
  and `createListValidation` (the active cell's list rule, the ▾ list with Alt+↓ and its keys,
  picking the underlying value, and `allows` for the cell editor's `validate`: `stop` refuses,
  `warning` and `information` note) with `listVerdict`, `listIndexOf` and `editorPickWrite`.
  `EditTransport` gains optional `readValidationList` with the wire type
  `SpreadsheetValidationList` (`ListValidationTransport`).
- `amba-office-render` (render-ts): the headless cell format, now maintained here:
  `createCellFormat` (the active cell's format read after a short delay with late answers
  dropped, one owner write per action on every selected area with one undo step, the format
  painter, the custom number code dialog and its preview, the format keys) and the format bar's
  pure rules (`cellFormatAction`, `patchedCellFormat`, `numberEntry`, `numberCodeProblem`, the
  number, date, border and alignment presets with label keys and icons). `EditTransport` gains
  optional `readCellFormat`, `format` and `previewNumberFormat` (`CellFormatTransport`) with the
  wire types `FormatAction`, `FormatStyle`, `BorderPreset`, `NumberPreset`, `NumberKind`,
  `SpreadsheetCellFormat`, `CellStyleChoice`, `SpreadsheetFormatResult` and
  `SpreadsheetNumberPreview`.
- `amba-office-render` (render-ts): headless find and replace, now maintained here:
  `createCellFind` (the find box's query, matches and current match over the host's search,
  one search in flight with only the latest query searched after it, next / previous from the
  active cell, the find box keys), `createCellReplace` (the replace row: the search with match
  case, entire cell, formulas or values, sheet or workbook; replace one and replace all, each
  one owner edit with one undo step; the status as keys) and the rules `isReplaceKey`,
  `findJumpIndex`, `findTotalText`, `cellsOfFlat`, `replaceStatusOf`. `EditTransport` gains
  optional `find`, `replaceFind` and `replace` (`FindTransport`, `ReplaceTransport`) with the
  wire types `SpreadsheetFindResult`, `ReplaceOptions`, `ReplaceLookIn`, `ReplaceWithin`,
  `ReplaceMatches` and `ReplaceResult`; `FindMarks` is exported for the grid painter's find
  highlights.
- `amba-office-render` (render-ts): headless freeze panes and drawing edits, now maintained
  here: `createFreezePanes` (freeze at the active cell, the top row, the first column and
  unfreeze, each one owner edit with one undo step, or in the view only when the file cannot be
  written) with `createFrozenView` and the rules `freezeMenu`, `freezeSplitOf`, `shownFreeze`;
  `createDrawingEdit` (select, drag to move, handles to resize, arrow nudges, Delete, Escape;
  each write one owner edit with one undo step) with the structural geometry `drawingAt`,
  `handleAt`, `dragBox`, `placementOf`, `placedAt`, `sheetBox`. `EditTransport` gains optional
  `freeze`, `moveDrawing` and `deleteDrawing` (`FreezeTransport`, `DrawingTransport`) with the
  wire type `DrawingPlacement`.
- `amba-office-render` (render-ts): headless pivot tables, now maintained here:
  `createPivotRefresh` (the file's pivots, "refresh pivot" inside a pivot and "refresh all" for
  the sheet, off with the host's reason for a pivot it cannot refresh), `createPivotCreate`
  (plan the block around the selection with the sort's planner, a dialog of its headers, create
  as one owner edit and show the pivot's sheet) and `createPivotFields` (a field panel whose
  changes are written after a pause, or held until applied, each one owner edit with one undo
  step), with the panel moves as `pivotFieldModel`, the rules `pivotAt`, `pivotFormat`,
  `pivotInput`, `sheetRef`, `pivotRangeA1`, `pivotMenuLabel` and the refusal readers
  `pivotRefusal`, `pivotCreateRefusal`, `pivotEditRefusal`. `EditTransport` gains optional
  `listPivots`, `refreshPivot`, `createPivot`, `pivotPanel` and `editPivot` (`PivotTransport`,
  `PivotCreateTransport`, `PivotFieldsTransport`) with the wire types `PivotInfo`, `PivotList`,
  `PivotCreateInput`, `PivotCreateResult`, `PivotPanel`, `PivotPanelResult`, `PivotEditInput`,
  `PivotAxis`, `PivotValue`, `PivotAggName` and `SheetRect`.
- `amba-office-render` (render-ts): the cell editor element's view, headless, now maintained
  here: `editorCellOf` (the cell or merge and the pane it shows in, over the structural
  `EditorViewGeometry`), `editorLookOf` (font, alignment, wrap, colours), `editorLayoutOf` (the
  element's style as plain data, clipped to its pane and kept mounted while scrolled away),
  `editorDom` with `editorNaturalStyle`/`editorWrappedStyle` (the textarea measures itself),
  `editorMeasurer`, `revealsEditorBeforeKey`, `holdsEditorScroll`, `isSecondaryPress` and
  `createEditorScrollLock` (caret and IME keys never scroll the grid; the wheel always does).
- `amba-office-render` (render-ts): dynamic-array spills, the number check and the workbook
  tidy, headless, now maintained here. `createSpillGuard` reads a sheet's spills once per file
  version and refuses Delete on part of a spill, with `spillAt`, `isSpillAnchor`, `partOfSpill`,
  `spillBoxes` (the outline) and `spilledFormulaAt` (the anchor's formula, dimmed).
  `createNumberCheck` compares stored formula values with a recalculation: marks, next and
  previous across sheets, accept one or all as one owner edit with one undo step, with
  `sheetCellRef`, `sortSheetCells`, `cellMarkBoxes` and `numberCheckPosition`.
  `createWorkbookTidy` offers the tidy only for a bloated workbook, runs it after the confirm as
  one owner edit with one undo step and takes the host's progress through `progress(phase)`
  (`TIDY_PHASES`, `OWN_FORMAT_DEFAULT_ON`, `tidyBytes`, an injectable clock). `EditTransport`
  gains optional `readSpills`, `numberCheck`, `acceptRecalculated`, `tidyInfo` and `tidy`
  (`SpillTransport`, `NumberCheckTransport`, `TidyTransport`) with the wire types
  `SpreadsheetSpillRange`, `NumberDiff`, `NumberCheckResult`, `SpreadsheetTidyInfo`,
  `SpreadsheetTidyResult` and `TidyProgress`.
- `amba-office-render` (render-ts): sheet tabs, headless, now maintained here.
  `createSheetTabs` keeps the tab list (the file's, or the parsed sheets until it loads), keeps
  a visible sheet active and runs add, rename, delete, duplicate, move, hide, unhide and tab
  colour as one owner edit each with one undo step, with the delete preview and the binary
  greying (`off`). `sheetNameProblem` checks Excel's sheet-name rules (`SHEET_NAME_MAX`,
  `SHEET_NAME_FORBIDDEN`); `parsedSheetTabs`, `sheetNeighbourPosition`. `EditTransport` gains
  optional `sheetTabs`, `changeSheets` and `previewSheetDelete` (`SheetTabsTransport`) with the
  wire types `SheetTab`, `SheetTabState`, `SheetTabList`, `SheetOp`, `SpreadsheetSheetsResult`
  and `SheetDeletePreview`.
- Edit-op truth-table tests for `.xls`, `.xlsb`, `.doc` and `.ppt`: every op of the xlsx,
  docx and pptx vocabularies, run on synthetic files through the host's entry points, is
  either saved (the saved file read again shows the change) or refused with a stable code.
- `amba-office-vue` (vue/), a new Vue 3 package (0.1.0): `Icon` (offline Iconify,
  `registerIconCollections`), `HelpTip`, `Tooltip` parts and `Switch` on Reka UI, with
  injectable i18n (`provideOfficeI18n`/`useOfficeI18n`, vi and en). Styles are `ao:`-prefixed
  Tailwind 4 utilities compiled into the committed `dist/amba-office-vue.css` (theme variables
  `--ao-*` and utilities only, no preflight); `npm run check:css` and the CI `vue` job fail when
  the sheet is stale.
- `amba-office-vue`: the office format bar, one toolbar for sheets, Word pages and slides.
  `OfficeFormatBar` draws a host adapter's `FormatControl`s (toggles, buttons, font and size
  comboboxes, colour palettes with recent colours, menus, an insert-table size grid and host
  slots) and reports `run(id, value)`; it fits one row (`fit`, the overflow into a "more" menu
  from the right end) or moves `secondary` controls into the menu below `narrowAt`. A control
  with a double-click (the format painter's lock) keeps the menu open until a press outside it.
  Also `fitControls`/`splitControls`, `officeKey`/`modKey`, the `FONTS`/`SIZES` lists, the
  caret-word and pending-format helpers (`caretWord`, `pendingWith`, `pendingAfterMove`,
  `pendingAfterEdit`, `withPending`), vi/en names for the bar, its built-in icons, and the
  theme tokens `--ao-color-card`, `--ao-color-muted` and `--ao-color-destructive`.
- `amba-office-vue`: the sheet tab bar and the find and replace bars of a spreadsheet grid, as
  views over a host model. `SheetTabBar` (with `SheetTabPopover`) draws a `SheetTabsPort`:
  "+", the sheet list with hidden marks, the tabs (active one raised, tab colours), rename in
  place with the host's name rule inline, drag to move, the delete confirm with the `#REF!`
  count, unhide and the tab colour palette (`SHEET_TAB_COLORS`); a right-click emits
  `requestContextMenu` with the items. `CellFindBar` and `CellReplaceBar` draw a `CellFindPort`
  and a `CellReplacePort` (count, ↑ ↓, replace one or all, match case, entire cell, look in,
  within). amba-office-render's `createSheetTabs`, `createCellFind` and `createCellReplace`,
  mirrored into refs, fit the ports. `useOfficeI18n().t` fills `{name}` placeholders; vi/en
  strings for the bars, their built-in icons, and the theme tokens
  `--ao-color-destructive-solid`, `--ao-color-warning-soft`, `--ao-color-warning-strong`,
  `--ao-color-tooltip`, `--ao-color-tooltip-foreground`, `--ao-shadow-dropdown` and
  `--ao-shadow-tooltip`.
- `amba-office-vue`: a spreadsheet grid's AutoFilter and "Sort…" views over a host model.
  `AutoFilterLayer` draws an `AutoFilterPort`: a ▾ button on each header cell of a filter (a
  funnel on a filtered column) and the open column's `FilterPopover` (sort A→Z / Z→A, clear,
  search ignoring tones, the checklist with "(Select all)" and "(Blanks)", OK/Cancel, keys),
  placed under its button inside the visible grid. With a `FilterRuleModel` (`rules`) a number
  or date column offers `FilterRuleForm`: conditions joined by And/Or, top 10, above/below
  average and date buckets; the model's label keys (the package's, or amba-office-render's with
  a `canvas_` prefix) take the package's strings. `SortDialog` draws a `SortDialogPort`: the
  column (named by its header cell), the order and "My data has headers". amba-office-render's
  `createAutoFilter`, `filterRule` and `createSortRange`, mirrored into refs, fit the ports. Also
  `colLetters`, vi/en strings for the views, their built-in icons and the theme token
  `--ao-color-primary-soft`.
- `amba-office-vue`: a spreadsheet's formula bar and function hint popup. `FormulaBar` takes
  plain props (address, text, `editable`/`editing`/`navigable`, the coloured `runs` of a formula
  being edited, `listOpen`, `dimmed`) and reports `begin`, `input`, `key` (Enter, Tab, F4, Esc,
  and ↑/↓ while a function list is open), `pointer`, `blur`, `commit`, `cancel` and `goto`, so
  the host's editor keeps the one draft and every key rule; ✓/✗ while editing, the chevron and
  the draggable bottom edge, and a Name box that jumps to a typed address. `FormulaHintPopup`
  draws a `FormulaHintListPort` (the function list and the argument hint under the focused
  field); amba-office-render's `createFormulaHintList`, mirrored into refs, fits it. Also
  `parseCellAddress`, vi/en strings, and the theme tokens `--ao-color-success`,
  `--ao-color-warning`, `--ao-font-mono` and `--ao-font-serif`.
- `amba-office-vue`: small spreadsheet grid controls. `ValidationDropdown` (the ▾ button and
  value list of a list-validated cell), `NumberFormatDialog` (a typed number format code with a
  live preview; the host passes `preview` and `codeProblem`), `SelectionStatsBar` (Sum,
  Average, Count, Numerical count, Min and Max of the selection, copy on click, a menu of the
  stats shown; `selectionStatText` by default or the host's `statText`), `StructureDialog`
  (Excel's Insert / Delete cells dialog over a `StructureDialogPort`; amba-office-render's
  `createStructureEdit`, mirrored into refs, fits it), `ZoomControl` and `ResizeGuide`. Also
  vi/en strings for the views.
- `amba-office-vue`: a spreadsheet's pivot views. `PivotFieldPanel` (the PivotTable Fields
  pane: source fields with checkboxes and search, the Filters / Columns / Rows / Values areas
  with drag and drop and keyboard moves, a chip menu for the aggregate, number format, date or
  step grouping and "Move to", layout, grand totals and deferred update) over a
  `PivotFieldsPort` whose `model` holds the moves (amba-office-render's `pivotFieldModel` fits
  it), and `PivotCreateDialog` (rows, date grouping, columns, values with an aggregate,
  filters, and a new sheet or a cell of this sheet) over a `PivotCreatePort`; amba-office-render's
  `createPivotFields` / `createPivotCreate`, mirrored into refs, fit them. Also `pivotRangeA1`
  and vi/en strings for the views.
- `amba-office-vue`: cell notes and place history. `NoteLayer` (a cut's marching ants, note
  corners with an agent dot or a resolved grey, and the note popover with its thread) and
  `NoteDialog` (the note or link box: thread, reply, Resolve / Reopen, Delete, link address);
  amba-office-render's `noteCorners`, `notePopover` and `CellNoteDialog` fit their types.
  `PlaceHistory` (the recorded writes of a cell, paragraph or shape, with who, when, why,
  old → new or a shape's change, and undo). A host action port: `HostAction` (`id`, `label`,
  `icon?`, `run(subject)`) adds the host's links to the note popover, and `HostActor` (`kind`,
  `name`, `badge?`, `reason?`) names a history entry's author; the views never name an agent
  or an app. Also the `agent` theme colour, the `mdi:history` and `mdi:undo` built-in icons and
  vi/en strings for the views.
- `amba-office-render` (render-ts): autoscroll math for a fill-handle or selection drag past
  the grid's edge (`autoScrollStep`, `autoScrollSpeed`, `scrollEdges`, `clampScroll`,
  `AUTOSCROLL_TICK_MS`): the speed per tick grows faster than the distance past the edge, up to
  a cap; the edges sit below the headers and the frozen panes. The timer and the DOM stay with
  the host.
- xlsx ops `insert_cells` and `delete_cells` (`{sheet, range, shift}`; `shift` is `right` or
  `down` for an insert, `left` or `up` for a delete; `delete_cells` takes `allow_ref_errors`):
  Excel's Insert / Delete Cells. The cells of the range's rows (right/left) or columns
  (down/up) move with their values, styles and formulas; references on every sheet whose span
  across the shift lies inside that band follow (others stay, as in Excel), and merges,
  conditional-format and validation ranges, notes (with their shapes) and hyperlinks move with
  their cells. Refused with the reason, nothing written: a table or pivot table in the moving
  cells, part of an array formula or a dynamic array's spill, part of a merged area, a
  conditional-format, validation or autofilter range the band cuts, and an insert that would
  push non-empty cells off the sheet. A range the full sheet wide (tall) is the entire-row
  (column) edit. `.xls` and `.xlsb` refuse them with `xls_structure_unsupported` /
  `xlsb_structure_unsupported`. New `RefEdit::ShiftCells` (with `RefEdit::line`,
  `RefEdit::in_band`) and `refs::area_span`; `xlsx::shift_cells::CellShift`.
- `amba-office-render` (render-ts), structure edits: Excel's Insert / Delete dialog with shift
  cells right/down (insert) and left/up (delete) besides entire row / column
  (`structureDialogOptions`, `defaultStructureChoice`, `openDialog`, `dialogOptions`,
  `setDialogChoice`, `confirm(choice?)`), `shiftCells(range, shift)` through the new optional
  transport call `shiftCells`, and `shiftRefusalKey` for the engine's refusals.
- `ViewWorkbook::validation_list_contains` / `validation_list_contains_in`: whether a typed
  value is in the list rule of a cell, checked against the whole source (an inline list, a
  range of any length, a defined name) as Excel checks it: trimmed, a shown text whatever its
  case, a written value (a date's serial, a price as stored) as it is. Each source is read once
  per workbook into a set; reading a truncated dropdown (`validation_list_in`) builds it, so the
  check is a lookup (100 000 values: under 1 µs after the read).
- `amba-office-render` (render-ts): `EditTransport.listAccepts` (optional) and
  `settleTruncated(rule, value, accepts)`. A typed value missing from a `truncated` list is
  checked against the whole source by the host; without `listAccepts` such a value is still
  accepted.
- A synthetic "replace all" bench (`cargo test --test perf_alloc alloc_replace_bulk --
  --ignored --nocapture`): 10 000, 50 000 and 100 000 cells of a 100 000-row sheet as one
  `set_cells` op, with the edit, the gate and the revision's cell diff measured.

### Changed

- `amba-office-render` (render-ts), structure edits: the dialog state is `{ action, choice }`
  (was `{ action, axis }`); `setDialogAxis` is replaced by `setDialogChoice`, and `confirm`
  takes a `StructureChoice`. Without `shiftCells` in the transport the dialog offers entire row
  and column only, as before.
- `amba-office-render` (render-ts), paste flow: a values-only paste now ends a pending cut
  (the mark goes and the cells do not move), as Excel ends a cut on any paste.
- `amba-office-render` (render-ts), fill handle: the double-click's scan has no fixed
  100,000-row cap any more (`FILL_DOUBLE_CLICK_ROWS` is gone); it stops at the sheet's used
  range (new optional `lastUsedRow` host callback, default the geometry's last row). The rule is
  the new pure `fillDownEnd` (Excel's: the left neighbour column, else the right one, must
  continue right below the source; the left one wins; the fill ends before the first gap).
- `amba-office-render` (render-ts), resize flow: AutoFit (a double-click on a column boundary)
  of a column without text now sets the sheet's default width whether the column is hidden or
  only widened, as Excel's AutoFit of an empty column does; a column already at the default
  width is not written. A visible empty column used to keep its width.

- `amba-office-render` (render-ts), Excel parity of the edit core: clicking another sheet's
  tab with a value edit open commits the edit and stays on the clicked sheet
  (`createFormulaPoint`); only a formula session kept for pointing returns to the edited
  sheet when it ends.
- List validation (`createListValidation`): Tab picks the highlighted item and moves right
  (Shift+Tab left); a rule with "Ignore blank" off (`allowBlank: false`) refuses an empty
  commit with its error; a host `confirm` shows Excel's error alert as a dialog (stop Retry /
  Cancel, warning Yes / No / Cancel, information OK / Cancel). The cell editor's `validate` may
  answer `"cancel"` (the editor closes without a write), and Delete clears without a check.
- Cell format (`createCellFormat`): the format painter has Excel's lock mode
  (`run("painter", "lock")` on a double-click; `painterLocked` in the state), a release on the
  painter's own button no longer pastes, format keys are refused before anything starts while
  the grid is read-only, and the date dialog starts on the locale's short date on a non-date
  cell (`shortDateCode`; a `dateSeed` option for the host; Vietnamese keeps `dd/mm/yyyy`).
- Replace (`createCellReplace`): the replace-all cap is a `cap` option (default
  `REPLACE_CAP`, 10,000), so the status names the host's own limit on one owner write.
- Sheet tabs (`createSheetTabs`): "very hidden" sheets are no longer offered for unhide or
  listed (`hidden()`, new `listed()`), and `unhide` refuses them, as Excel's Unhide dialog;
  `insertBefore(sheet?)` and `handleKey` (Shift+F11) insert a sheet before the active one
  in one write; `newSheetName` and `sheetTabsKeyAction` are exported.
- `insert_cells` / `delete_cells`, Excel parity: inserted cells take the format of the cell
  above (shift down) or to the left (shift right), Excel's "Format Same As Above / Left", with
  the `insert_rows` guard (General when the cells that moved on have another number format).
- `insert_cells` / `delete_cells`: pictures, shapes and charts now move with the shifted cells
  ("Move and size with cells"): an object in the band follows its cells and grows or shrinks
  when the shift cuts it (`editAs="oneCell"` moves only, `editAs="absolute"` stays); one that
  reaches out of the band moves whole when its top-left cell shifts. The shift is refused, with
  the reason, when only part of an object would move. render-ts: `shiftRefusalKey` answers the
  new `canvas_shift_refused_object` for it.
- `insert_cells` / `delete_cells`: a table is refused only when the band holds part of its
  width (shift down/up) or height (shift right/left). Shifting down moves a table whole or grows
  it by the cells inserted in its body, shifting up shrinks it (never through its header row);
  shifting right or left moves it whole. Its `ref`, autoFilter and sort range follow; formulas
  that name it are unchanged and keep pointing at it. Pivot tables stay refused.
- `insert_cells` / `delete_cells` right or left inside a table's columns, with a band that
  holds the table's whole height, now add or remove table columns as Excel does (they were
  refused): inserted columns get the lowest free `Column1`, `Column2`, … names (written in the
  header row) and new ids; `ref`, autoFilter (its filter columns renumbered) and sort follow;
  the remaining columns keep their calculated formulas and totals-row functions; structured
  references to a removed column become `#REF!`, refused unless `allow_ref_errors`. Deleting
  every column of a table this way is refused (`would delete every column of table`); a band
  holding only part of the table's height stays refused, now with Excel's reason (the
  operation would shift only part of the table's cells). render-ts: the refusals still map to
  `canvas_shift_refused_table`.
- List rules that hide the in-cell arrow (`showDropDown="1"`) are now reported by
  `ViewWorkbook::validation_list(_in)`, marked with the new `ValidationList::arrow_hidden`
  (`arrowHidden` on the wire), and checked by `validation_list_contains(_in)`: Excel still
  validates typed values against them. render-ts: `SpreadsheetValidationList.arrowHidden`
  (optional); `createListValidation` checks typed values against such a rule but `hasList()` is
  false, so no ▾ button or list is offered and Alt+↓ does not open one.
- The crate no longer ships the npm packages: `vue/` (and any `node_modules/`) join
  `render-ts/` in `exclude`.
- `amba-office-render` and `amba-office-vue` export only their entry points (and the
  stylesheet for `amba-office-vue`); deep `src/*` imports are no longer exported. Both still
  ship `src/` (the render source maps point at it; the Vue package is compiled by the
  consumer's bundler). `amba-office-render` builds `dist/` on `npm pack`/`npm publish`
  (`prepack`). Both gain `homepage`, `bugs`, `keywords` and `engines` (Node 18+).

### Fixed

- `amba-office-render` (render-ts): a number shows `####` only when it really does not fit.
  The `####` test now runs on the text before its `*x` fill is expanded and with a small
  epsilon, so an accounting zero (`" -   "`) or another fill-formatted number no longer turns
  into `####` by float error at a fractional paint ratio (Retina at 90 % zoom, dpr 1.8);
  `expandFill` never makes a fitting text wider than the room. A number (and a `General`
  number's digits) fits when either its width at the screen's precision or its Excel width
  (glyph advances on whole pixels, as Excel lays it out) fits, so `1,008,948` shows in a 71 px
  column at dpr 2. New: optional `Measurer.excelWidth`, `fitsWidth` and `FIT_EPS`.
- The recalculation after an edit computes formulas with structured references: calculated
  columns (`[@Qty]*[@[Unit price]]`, `[[#This Row],Qty]`) take the same row's cells, and
  `Table1[Qty]`, `[Qty]`, `Table1[[#Data],[A]:[B]]` and `Table1[]` the table's data rows;
  forms it cannot place (`#All`, `#Headers`, `#Totals`) keep their cached value as before.
  Error literals in a formula (`#REF!` left by a deleted column, `#N/A`) are its error, which
  `IFERROR` catches; a formula holding `#REF!` that evaluates to it caches `#REF!`
  (`t="e"`) instead of its old value.
- `amba-office-render` (render-ts): select all follows Excel. `selectionKeyAction` returns
  `{ kind: "selectAll" }` for Ctrl/Cmd+A (was a `selectRect` of the used range); the host runs
  `selectAll(geo, s, filled)`: the current region around the active cell (`currentRegion`,
  Ctrl+Shift+*: filled neighbours, diagonals included), then the whole sheet on a second press,
  or at once on an empty or isolated cell. `selectSheet(geo, s)` is the corner: the whole sheet
  (`SHEET_RECT`). Both keep the active cell. Excel's table steps (data, then headers) are not
  taken. `SelectionState` gains an optional `rect` for ranges not spanned by anchor…active, and
  `selectRect` keeps a range reaching past the laid-out grid (whole rows to XFD, whole columns
  to row 1048576) whole instead of cutting it at the grid's last laid-out row or column, with
  its anchor-side cell active. New `selectKeepingActive`, `selectAllRect`, `isWholeSheet`,
  `clampToUsed` (whole axes cut at the used range for consumers reading or writing cells) and
  the `CellFilled` type. `GridViewer`: the corner and `selectAll()` select the whole sheet,
  Cmd/Ctrl+A the current region then the sheet, header ranges run to the sheet's end; copies
  still stop at the used range.
- `amba-office-render` (render-ts): `resizeTargets` resizes every selected column (row) only
  when whole columns (rows) are selected, to the sheet's last row (column); C1:D202 on data
  ending at row 202 with D's border dragged resizes D alone, as in Excel.
- `amba-office-render` (render-ts): `selectionTsv` cuts whole rows / columns at the used
  range; `fillHandleBox` shows no handle for whole rows, columns or the sheet.
- `amba-office-render` (render-ts): `wholeOf` reads a selection as whole columns only when it
  spans the sheet's full row range (1..1048576, a column header) and as whole rows only when
  it spans every column (A..XFD, a row header), as Excel does. A range that merely reached the
  last used row or column (C1:D202 on data ending at row 202) was read as whole columns, so
  ⌘⇧= / ⌘- inserted or deleted entire columns or rows without the shift dialog. New
  `SHEET_ROWS` / `SHEET_COLS`: hosts select from headers to their last row or column; the
  geometry argument of `wholeOf` / `structureMenu` is now optional.
- `amba-office-render` (render-ts): Alt+↓ on a cell whose list rule hides the in-cell arrow
  (or has no values) is handled by the list validation model (`handleKey` returns true) and
  opens nothing, so a host no longer moves the selection down; Excel stays on the cell.
- Deleting a table column (`delete_cols`, `delete_cells` shifting left) now turns the
  `[#This Row],Name` form of a structured reference into `#REF!` too: the 2007 spelling of
  `[@Name]` that some writers emit (`[[#This Row],Qty]`, a bare column name after the
  comma), with or without the table name. It was left in place, naming a column that no
  longer exists.
- Threaded comments (`xl/threadedComments`) now follow their cell on `insert_rows`,
  `delete_rows`, `insert_cols`, `delete_cols`, `insert_cells` and `delete_cells`, as their legacy
  notes already did; they stayed on the old cell. A thread on a deleted cell goes with its
  replies, and the part goes with the last thread (the workbook's persons list stays).
- List validation no longer accepts any typed value once the source holds more than 1 000
  values (the dropdown's cap): a host with `listAccepts` checks it against the whole source.
- Batch cell writes (`set_cells`, `set_range`, `set_format`, `set_cell_xf`, appended rows,
  pivot output) on a long sheet no longer slow down with the square of the batch: each written
  cell found its row by walking every row before it. A batch now looks rows up in an index
  built once (a sheet whose rows are out of order still takes the walk). One `set_cells` of
  100 000 cells on a 100 000-row sheet: apply 36.5 s → 0.8 s (debug build).
- A date number format on a number cell (`set_cell_xf` to a date XF, or `set_format` with a
  date `num_format`) now saves on `.xls` and `.xlsb`: the save gate's calamine check counts a
  cell calamine reads as a date as its serial number, so only a real value change is refused.
- `set_row_height` and `grow_row_height` now deserialize from JSON (`{"rows":{"1":40}}`):
  their row-number keys are read from the string keys of a JSON object.
- Binary saves no longer report success for an edit the saved file does not carry. Refused
  before anything is written, with `xls_edit_unsupported` / `xlsb_edit_unsupported`: on
  `.xls`, hiding or showing a sheet, a tab colour, a hyperlink, a new note or comment thread,
  and a new conditional format or data validation on a sheet that had none; on `.xlsb`,
  hiding or showing a sheet and a tab colour. On `.ppt`, a new slide whose shapes have a
  fill, line, geometry, rotation or flips (a duplicated slide) is refused with
  `ppt_shape_unsupported` instead of being saved as plain text shapes.
- A row grown to an automatic height (`grow_row_height`, a line break typed into a cell) is
  saved into `.xls` and `.xlsb` as a custom height; it was dropped.
- The `.xls` and `.xlsb` binary gates compare those sheet states (visibility, tab colour,
  links, notes, threads, conditional formats, validations) in their round trip, and the
  `.ppt` gate compares each slide shape's kind, flips and other properties (fill, line,
  geometry), so they cannot drop silently again.

## [0.7.2] - 2026-12-17

### Fixed

- `preview::Document::prefetch_layouts` no longer lists (and reads again) a sheet read in
  full by `finish_sheet` whose fonts the host has not asked for yet.

### Added

- `preview::Document::sheet_drawings(sheet)` → `SheetDrawings { drawings, fonts }`: the
  charts, pictures and shapes anchored on a visible sheet, each with its cell anchor
  (`from`/`to` as `CellPoint`), size in CSS px, `DrawingKind`, `native` flag and AMBD bytes,
  plus the fonts they use (for `font_data`). `Document::sheet_drawings_json(sheet)` gives the
  same as camelCase JSON with the AMBD in base64. Reads the whole sheet for exact anchors,
  kept per sheet, dropped by `set_locale` with another locale, filled by the layout prefetch.
- Incremental prefetch: `LayoutPrefetch::run_next()` reads one sheet off the document,
  `Document::finish_prefetched_sheet(PrefetchedSheet)` keeps it under a short lock, and
  `LayoutPrefetch::prioritize(sheet)` (or a `PrefetchQueue` handle from `queue()`, for
  another thread) moves a clicked sheet to the front or reports it `InFlight`. `run()` and
  `finish_prefetch` keep working on top of the steps; both finishes now skip a sheet the
  document already read.
- render-ts `GridViewer` option `fetchDrawings(signal)`: charts, pictures and shapes painted
  above the cells, scrolling with them, clipped to their frozen pane and following the zoom;
  fetched once per sheet when its layout is complete and kept per sheet. New exports:
  `paintCharts`, `decodeCharts`, `loadChartImages`, `chartOrigin`, `resolveChartFont` and
  the `SheetDrawingsJson` types; event `drawingerror`.
- `examples/preview --grid S` lists the sheet's drawings with their timings;
  `--bench --drawings [--save file.xlsx]` times them on a sheet of 11 charts.
- `examples/preview --bench --switch --save <file.xlsx>` writes the synthetic multi-sheet
  workbook of the switch bench, to time tab switches in a host.

## [0.7.1] - 2026-12-17

### Added

- `preview::Document::sheet_names` (the visible sheets, reads no sheet) and
  `Document::sheet_page_count(sheet)` (one sheet's printed pages, planned on demand and
  kept, its error too).
- `preview::Document::prefetch_layouts` → `LayoutPrefetch` (`Send`), whose `run()` reads
  every sheet whose layout is not kept yet, with its exact layout and fonts, on any thread;
  `Document::finish_prefetch(PrefetchedLayouts)` keeps the result. Honours the deadline and
  cancel token; a stopped run keeps nothing.
- `SheetInfo::pages_error` (new field; `SheetInfo` is `#[non_exhaustive]`).
- `amba-office-render` (render-ts): `GridViewer.reset(layout)` with the layout's
  `sheetIndex` keeps each sheet's decoded tiles (one LRU of 96 tiles for all sheets,
  `GRID_CACHE_SIZE`), scroll position, zoom and selection; switching back repaints from the
  cache at once with no fetch. A sheet with no kept tile keeps the old frame until its first
  tile arrives (at most `GRID_SWITCH_HOLD_MS`, 250 ms). `SheetLayoutJson` types
  `sheetIndex` and `sheetNames`.
- `examples/preview --bench` ends with a "switch sheets" table (`--bench --switch` alone).

### Changed

- `preview::Document` keeps, per sheet read in full, the whole sheet (all sheets together
  up to 8 million cells, least recently used dropped first), its exact layout and layout
  JSON, its `sheet_fonts` list and its print plan. A second `sheet_layout`,
  `sheet_layout_json`, `sheet_complete` or `sheet_fonts` of the sheet takes microseconds
  and its tiles come from the kept sheet; set_locale keeps them (neither depends on it).
  Once a sheet's exact layout is kept, its tiles are always served from the whole sheet.
- `preview::Document::sheets` no longer fails the whole list when one sheet cannot be
  planned (a print area that would print more than 5,000 pages): that sheet is listed with
  `pages` 0 and `pages_error` set. A deadline or cancel still fails the call.

- Reading a worksheet for the viewer (`xlsx::view`) no longer lays out wrapped text of a
  row whose stored height wins anyway, and lays out a repeated text once per column width
  and style: the 20,000 × 60 input sheet of the switch bench reads in 175 ms instead of
  530 ms (release). Row heights are unchanged (a test compares both paths).
  `xlsx::view::sheet_layout` itself takes about 2 µs there and is unchanged.

### Fixed

- Switching tabs round-robin over more than 3 sheets parsed each sheet again on every
  switch (the workbook keeps 3 parsed sheets), so `sheet_layout_json` cost a full sheet
  read (190 ms in release on a real 8 MB workbook) each time; see Changed.

## [0.7.0] - 2026-12-17

### Fixed

- `preview::Document::page_text` / `sheet_page_text` ran neighbouring cells of a printed
  row together ("100000########" for an ID before a date that prints `#`s). A run now ends
  after its last glyph's real advance, a clip boundary between runs (a cell that clips its
  text) separates them, and the gap that adds a space is 0.1 em (0.25 em between a letter
  and a letter or digit, so a word split into runs by a font change stays whole).
  `amba-office-render` (render-ts) `buildPageText`, used by find and copy, applies the same
  rule.
- Printed sheet pages on a font library without an Office font or its metric twin (system
  fonts only, Calibri falling back to a wider face) decided "does the number or date fit,
  else `####`" with the fallback face's widths. With the `bundled-fonts` feature the
  decision now uses the bundled twin's widths (Carlito for Calibri, Caladea for Cambria,
  Liberation Sans/Serif/Mono for Arial, Times New Roman and Courier New), as Excel does
  with the real font; the text is still drawn in the fallback face. The grid tiles already
  measured with the twins.

- `amba-office-render` (render-ts): `GridViewer` drew gaps inside words ("Total deb it"),
  most visibly in bold cells on a host without the cell's font. The text measurer remembered
  the last font it set on the canvas context, but the painter (headers, `save`/`restore`)
  changes `ctx.font` too, so glyphs could be measured in another font than they are drawn
  in; it now sets the font on every uncached measure and puts the painter's back. And a
  cell's text, drawn in pieces on pixel-snapped positions, was split using single-glyph
  advances while the browser kerns inside a piece (`To`, `Ta`): pieces are now placed from
  the browser's own width of the piece so far.

### Added

- Progressive grid read: the first `sheet_layout` / `sheet_tile` of a sheet reads its head
  only (2,048 rows past the rows asked, at least `Limits::max_thumb_cells` cells), so the
  first screen of a 100 MB workbook comes in milliseconds instead of seconds. A tile past
  the head grows it (twice the rows or more), or reads the whole sheet once that is past
  half of the rows `<dimension>` declares. `preview::Document::sheet_complete(sheet)` reads
  the whole sheet and returns its exact layout; `Document::sheet_loader(sheet)` →
  `SheetLoader::load()` (any thread, `Send`) → `Document::finish_sheet(loaded)` does the
  same read off the document while tiles keep coming from the head. A stopped full read
  leaves the head in place. A head's tiles lack what the file writes after the cells
  (merges, conditional formats, hyperlinks) and the values of uncached formulas until the
  sheet is complete. `sheet_find` reads the whole sheet first; `sheet_fonts` on a head lists
  the fonts of every cell style (a superset).
- `amba-office-render` (render-ts): `PageViewer` fires `countchange` (`{ count, exact }`)
  after the page count grows, is truncated by a `null` page or becomes exact, and on
  `reset`; `pageCount()` already returns the new count when it fires.
- `amba-office-render` (render-ts): `splitFramedPage(buf)` → `{ meta, ambd }` reads a page
  framed as `u32` length + JSON + AMBD, for one IPC round trip per page.
- docs/INTEGRATING.md: "Host patterns" (one round trip per page, a font index table, Edit >
  Copy on macOS, one `Document` per open file, `countchange`).
- `amba-office-render` (render-ts): `GridViewer.updateLayout(layout, { refetch })` takes a
  grown or completed layout of the same sheet, keeping scroll, zoom, selection and find;
  tiles cut by the old extent are fetched again, and a complete layout refetches every tile
  while the old ones stay painted. `SheetLayoutJson` gains optional `complete` and
  `rowsRead`.

- `amba-office-render` (render-ts): `GridViewer`, a read-only spreadsheet grid for a host
  webview, from `sheet_layout_json` and AMBT v1 tiles (`fetchTile(rows, cols, signal)`,
  half-open blocks of 64 × 32, at most 3 in flight, aborted off screen, decoded LRU). One
  canvas sized to the viewport and scaled by the device pixel ratio and zoom paints only
  the visible cells with the AMBA app's grid painter (fills, patterns, borders, number-format
  colours, alignment, wrap, shrink, rotation, overflow, merges, gridlines, data bars and
  icons, frozen panes, row and column headers, `headers: false` to hide them). Selection
  (click, drag, shift-click, headers, Cmd/Ctrl+A), arrows, PageUp/PageDown, Home/End,
  Cmd/Ctrl+C as TSV and a `selectionchange` event in A1; `find(query, { caseSensitive,
  wholeCell })`, `findNext`, `findPrev`, `clearFind` through the host's optional `findCells`
  (`sheet_find`) or else over the loaded tiles only (`loadedOnly`); `setZoom`,
  `scrollToCell`, `reset(layout)`, `destroy`. `SheetTabs`, an optional tab strip for the
  `sheets()` names. The grid's parts (`decodeTile`, `SheetGeometry`, `paintFrame`,
  `SheetLayoutJson`) are exported too.
- `preview::Document::page_display(index)` and `preview::PageDisplay` (`#[non_exhaustive]`):
  a page as an AMBD display list (`display::codec::encode`) with its size in points,
  `simplified`, and the distinct fonts its glyph runs use (`preview::FontUse`: family, weight
  and italic as a canvas painter names them, plus `synthetic_bold` and `synthetic_italic`).
  Same pages, errors, limits, deadline and cancel behaviour as `render_page`, which shares
  its code path; no pixels.
- `preview::Document::sheets()` and `preview::SheetInfo`: a workbook's visible worksheets
  with their printed page counts and paper size; `Document::sheet_page_display(sheet, index)`
  draws a page of any of them. Each sheet is planned once per `Document`, so paging through
  a sheet no longer plans it again for every page.
- `preview::Document::page_sizes()` and `preview::PageSizes`: the page count (when known,
  and whether exact), the default page size and exact per-page sizes when already laid out,
  without layout.
- `preview::Document::font_data(&FontUse)`: the font file bytes of the face the layout used,
  for a host's `FontFace`.
- `examples/preview`: `--display N` (writes `<file>.ambd`, prints its size and fonts),
  `--sheets`, and `page_display(mid)` and `sheet_page_display` columns in `--bench`.
- `docs/INTEGRATING.md`: "Viewer: drawing pages yourself" (the calls, the font registration
  contract and the AMBD version check).
- `amba-office-render` (render-ts): text selection, copy and find in `PageViewer`. A page
  text model (`buildPageText`: graphemes of the glyph runs in paint order with boxes at the
  painter's pen positions, spaces and line breaks added); mouse drag, double and triple click
  selection across pages, painted on an overlay above the canvas; Cmd/Ctrl+C copy
  (`navigator.clipboard`, else the `copy` event); `getSelectionText()`, `selectAll()`,
  `clearSelection()` and a `selectionchange` event; option `selectable` (default true).
  `find(query, { caseSensitive, wholeWord })`, `findNext()`, `findPrev()`, `clearFind()` and a
  `findprogress` event: NFC and case folding, page by page from the current page, at most 2
  page loads at once through the new optional `fetchText(index, signal)` or `fetchPage`, page
  text kept in an LRU of 200 pages, aborted on a new query. The package's specs also run
  standalone (`vitest.config.ts`, jsdom), and CI has a `render-ts` job (Node 22, `tsc`,
  Vitest).
- `docs/INTEGRATING.md`: select, copy and find in the viewer section.
- `preview::Document::sheet_layout(sheet)` and `sheet_layout_json(sheet)`: the geometry of a
  visible worksheet for a scrolling grid (`xlsx::view::sheet_layout`; `SheetLayout`,
  `AxisRun`, `Frozen` and `CellRange` re-exported from `preview`), the JSON with
  `sheetNames`, `sheetIndex` and `date1904`.
- `preview::Document::sheet_tile(sheet, rows, cols)`: a window of a visible worksheet as an
  AMBT tile (`xlsx::tile_codec`), from the workbook read once per `Document` with its sheets
  and resolved styles kept. `Document::set_locale` / `locale` choose the locale of its number
  formats (default en-US, as printed pages).
- `preview::Document::sheet_fonts(sheet)`: the fonts a sheet's cell styles name, as a grid's
  CSS font names them, each with the face the font library resolves; `font_data` returns
  their bytes.
- `preview::Document::sheet_find(sheet, query, FindOptions)` and `preview::SheetMatches`
  (`#[non_exhaustive]`): cells whose shown text contains (or equals) the query, row-major,
  case-insensitive by default, capped at the new `Limits::max_find_results` (10,000) with a
  `truncated` flag.
- `preview::Document::page_text(index)` and `sheet_page_text(sheet, index)`: the plain text
  of a page in paint order, cheaper than `page_display`, for a viewer's find.
- `examples/preview`: `--grid S`, `--text N`, and `page_text(mid)`, `sheet_tile first /
  next` and `sheet_find` columns in `--bench`.
### Changed

- `preview::Document::sheet_layout` returns `preview::GridLayout` (`#[non_exhaustive]`:
  `layout`, `complete`, `rows_read`) instead of `SheetLayout`; `sheet_layout_json` gains
  `complete` and `rowsRead` (null when complete).

## [0.5.0] - 2026-12-16

### Added

- `preview::Document::render_page(index, max_px)`: page, slide or printed sheet page `index`
  (0-based) drawn (`ThumbSource::Rendered`, never the embedded thumbnail), on the same code
  path as `thumbnail`. A Word document is laid out only up to that page; `Error::OutOfRange`
  past the last page, `Error::TooLarge(Limit::Pages)` past `Limits::max_pages` of a longer
  one. A workbook's pages are the printed pages of its first visible sheet, as in `to_pdf`,
  read in full (`Limits::max_thumb_cells` is for `thumbnail` only).
- `preview::Document::info()` and `preview::Info` (`#[non_exhaustive]`): title, subject,
  author, last modified by, created and modified dates as stored, application, the first
  page's size in points, and a page count when known without layout (slides counted, else
  app.xml's stored `Pages`, flagged by `Info::pages_stored`). Reads the property parts and
  the main part only; no layout. Binary files report what their conversion carries over.
- `examples/preview`: `--info`, `--page N`, and `info` and `render_page(mid) 1024` columns in
  `--bench`.
- The `preview_thumbnail` fuzz target and the crate's mutated-file test also run `info` and
  `render_page`.
- `preview::Cancel`: a cancel token (`Clone + Send + Sync`, `new`, `cancel`, `is_cancelled`)
  checked at the same points as the deadline; `Limits::with_cancel`, `Limits::cancel` and
  `Error::Cancelled`. `Document::set_cancel` and `Document::set_deadline` give an open document's
  next calls a fresh token or deadline.
- `Limits::max_thumb_cells` (default 10,000) and `Limits::with_max_thumb_cells`: a workbook's
  thumbnail reads at most that many cells of its first sheet, skips the rest of its rows and
  draws page 1 from them.
- `examples/preview --bench` reports each call's peak heap (a counting allocator in the
  example only) and adds 100 MB synthetic files (a docx of pictures, a docx with 60 MB of body
  XML, a 100 MB xlsx); `--save <dir>` writes the bench files.
- CI (`preview-bench`, report only): the bench with `--system-fonts` on a GitHub
  windows-latest runner, its table uploaded as an artifact.

### Changed

- Binary conversions (`.doc`, `.ppt`, `.xls`, `.xlsb`) check the preview's deadline and cancel
  token inside their record, character and row loops, not only before and after.
- A workbook thumbnail no longer reads and plans the whole first sheet (5 MB xlsx: see
  `BENCH.md`); `to_pdf` still reads every cell and is unchanged.
- A Word thumbnail of a long document lays out its first page from the first 2 MB of body
  XML (plus the final section properties), so a huge body no longer builds its whole tree.
- Previews share the package bytes with the readers instead of copying them per call, and a
  Word layout no longer keeps a second copy of the main part's XML and tree.
- Conditional formats' `timePeriod` rules take a fixed today (2000-01-01, as print headers
  do) inside a preview, so the preview never reads the clock or the time zone.
- An embedded thumbnail of one flat colour (a template's white placeholder) is ignored and
  page 1 is drawn instead (`ThumbSource::Rendered`).
- `FontLibrary::resolve` with no bundled faces: a missing metric twin falls back to the family
  it stands for (Carlito → Calibri, Caladea → Cambria, Liberation → Arial, Times New Roman,
  Courier New), then to common system families of the requested class, then to the first
  face that is not a symbol, emoji or last-resort face. Libraries with the bundled faces
  resolve as before.

## [0.4.0] - 2026-12-15

### Added

- `preview`: thumbnails and PDFs of Office files for file browsers, from bytes.
  `Document::open(bytes, name_hint, &Limits)` sniffs the format from the content
  (`preview::sniff`) and checks the package without laying it out; `thumbnail(max_px)` returns
  straight RGBA with its source (`ThumbSource::Embedded` for the file's own
  `docProps/thumbnail.*`, else `Rendered`: page 1, slide 1 or the first printed sheet page);
  `page_count()`, `to_pdf(Option<Range>)` (feature `pdf`) and `simplified()`. Typed errors
  (`Encrypted`, `Unsupported`, `Corrupt`, `TooLarge(Limit)`, `Timeout`, `OutOfRange`), caps on
  input size, zip sizes, XML depth, pages and output pixels, and a cooperative deadline.
  `Document::open_with_fonts` takes a shared `Arc<FontLibrary>` (for example with the system
  fonts loaded once). No threads, network, processes, file writes or environment reads on
  this path, and no panics: the entry points are fuzzed (`preview_thumbnail`, `preview_pdf`)
  and a crate test runs them over 5,000 mutated files and a broken-file corpus.
- `examples/preview`: preview a file with timings, or `--bench` a synthetic set (numbers in
  `BENCH.md`).
- Features `fallback-fonts`, `pdf` and `legacy` (all in the default set, so default builds
  are unchanged). `default-features = false` now leaves out Noto Sans and Fira Mono, PDF
  output and the binary formats; see `docs/INTEGRATING.md` for what each adds to a binary.

### Changed

- `default-features = false` no longer includes Noto Sans, Fira Mono, PDF output or the
  `.doc`/`.ppt`/`.xls`/`.xlsb` modules. To keep the 0.3 behaviour without the metric twins,
  use `default-features = false, features = ["fallback-fonts", "pdf", "legacy"]`.
- lopdf is used without its default features (no rayon, no clock), and the crate no longer
  turns on `rust_xlsxwriter`'s `zlib` feature, so the crate builds without C zlib.
- The XML reader and the Word, slide and worksheet loops check the preview's deadline and
  XML depth cap; outside a preview call nothing is set and behaviour is unchanged.

## [0.3.0] - 2026-12-15

### Changed (breaking)

These types are now `#[non_exhaustive]`, so that later releases can add ops, variants and
fields in a minor or patch release instead of a breaking one. Marking them is itself a
breaking change, made once here: a `match` on one of the enums outside the crate needs a
wildcard arm, and the structs can no longer be built with a struct literal (or `..Default`
update syntax) or destructured exhaustively outside the crate.

- Enums: `xlsx::ops::Op`, `docx::ops::Op` (new engine ops every release),
  `docx::table_edit::TableEdit` (table edit kinds), `docx::build::BlockSpec` (block kinds of
  a built document), `xlsx::cond_format::CfKind` (conditional format rule kinds read) and
  `xlsx::scope::Obj` (sheet object kinds an edit scope names).
- Structs read from a chart part: `chart::Chart`, `chart::PlotGroup`, `chart::Series` and
  `chart::Axis` (`PlotGroup` gained `bands` and `Axis` gained `major_ticks` / `minor_ticks`
  in 0.2.0). Their fields stay public to read.
- `text::ParagraphProps` (gained `justify_shrink` in 0.1.0). Start from
  `ParagraphProps::default()` and set fields with the new `with_*` builders
  (`with_align`, `with_indent_left`, `with_indent_right`, `with_first_line`,
  `with_line_spacing`, `with_space_before`, `with_space_after`, `with_tabs`,
  `with_default_tab_interval`, `with_decimal_separator`, `with_rtl`, `with_justify_shrink`),
  or assign the public fields.

### Added

- `pptx::shape_states::top_level_groups`: per slide the top-level groups themselves (id,
  name, own frame and fill), each with the texts of its members in tree order, joined by a
  blank line. `shape_states` is unchanged: it still lists the members, not the groups.
- `Workbook::resolve_comment` (and the `resolve_comment` op) on a cell with a plain legacy note
  turns the note into a one-comment thread before marking it resolved (the legacy format has
  no resolved state); `done: false` reopens a thread (removes `done`) and leaves a plain note
  as it is. The `workbook` vocabulary's `set_cells` takes an optional `done`: `true` resolves
  the note on every cell given, `false` reopens it (after `note`, when both are given; `done`
  with `note: ''` is refused).
- `.xlsb`: threaded comments (replies, edits, resolve/reopen, delete) are read into the xlsx
  twin and saved back as their XML parts with the persons list, relationships and content
  types; the legacy note that stands for a thread stays in sync and carries the thread id.
  Note edits on a workbook with threaded comments are no longer refused.

## [0.2.0] - 2026-12-11

### Changed (breaking)

The next release of the crate must be 0.2.0.

- `pptx::ops::Op` is now `#[non_exhaustive]`; a `match` on it outside the crate needs a
  wildcard arm. It gains two variants, `Op::AddTableColumns` and `Op::DeleteTableColumns`
  (`add_table_columns`, `delete_table_columns`): insert empty columns (copies of a
  neighbour column's width and cell properties) and delete columns of a slide table. A
  table that an insert would push past the slide's right edge is narrowed to fit; a delete
  makes the table narrower.
- `add_table_rows` with `after: 0` now inserts above the first row (it used to insert after
  row 1).
- `display::Item` is now `#[non_exhaustive]` and gains `Item::Shadow` (a soft shadow of a
  filled path: offset, blur and colour; `DisplayListBuilder::shadow`). The raster blurs it
  (three box passes), the PDF writer stacks four translucent copies, and the binary format
  `AMBD` gains version 3 with opcode 12 (`codec::VERSION` is now 3; `codec::VERSION_2` is
  new). Lists without shadows still encode as version 1 or 2, byte for byte as before.
- `chart::Kind` is now `#[non_exhaustive]` and gains `Kind::Stock { hi_low, up_down }`
  (new types `chart::StockLine` and `chart::UpDownBars`).
- `chart::Kind` gains `Kind::Surface { wireframe }`, and `chart::PlotGroup` gains a `bands`
  field (the band colours of a surface chart, empty for other types).
- `chart::Axis` gains `major_ticks` and `minor_ticks` (new enum `chart::TickMark`: `Out`,
  `In`, `Cross`, `None`); a struct literal of `Axis` outside the crate must set them.
- A line, scatter or radar series line that the part does not style is now 3.75 pt wide
  (it was 2.25 pt), the OOXML default other readers draw.
- `chart::parse` no longer refuses a pie or doughnut combined with bar, line or area groups,
  and a pie group's `PlotGroup::axes` is now always `None`.

### Added

- `docx::para_places::body_paragraphs`: the body paragraphs of a document in layout order,
  each with its `w14:paraId` (when present), the body block it sits in and its text, to follow
  one paragraph across versions of a file (`para_id` reads the id of one paragraph).
- `pptx::shape_states::shape_states`: per slide (by stable id) every shape with its text, its
  own frame and its own fill, to tell a shape's text, move, resize and fill changes apart
  across versions of a deck.
- `xlsx::threads`: threaded comments (a cell note with replies, as Excel 365 saves them):
  `Workbook::reply_comment`, `Workbook::resolve_comment` and `Workbook::read_threads`, with
  `xl/threadedComments/*.xml`, `xl/persons/person.xml` and the legacy note that stands for the
  thread (`tc={id}` author, the thread as plain text). A reply to a cell with a legacy note turns
  the note into the first comment of a thread. `set_comment` on a thread replaces its first
  comment and keeps the replies; `delete_comment` removes the thread too; `read_notes` reads a
  thread's note as its first comment. New engine ops `reply_comment` and `resolve_comment`
  (`xlsx::ops::Op::ReplyComment`, `Op::ResolveComment`; adding them to the exhaustive `Op` is
  part of the 0.2.0 break). The `workbook` vocabulary's `set_cells` takes an optional `note`:
  the text goes on every cell given (a reply where a note is, `''` deletes), and with a note a
  null value leaves the cell as it is.
- Charts draw axis tick marks (`c:majorTickMark`, `c:minorTickMark`: out, in, cross, none;
  cross when the element is missing) on category, value, scatter and radar axes, 3.75 pt
  long (minor ones half that, five per major interval of a value axis).
- Surface charts (`c:surfaceChart`, and `c:surface3DChart` seen from the top) are drawn
  natively as a contour map: bands that follow the value axis' major unit, filled in their
  `c:bandFmts` colours or Office's automatic ones, contour lines for `c:wireframe`, category
  and series labels, and a legend of the band ranges.
- A pie or doughnut combined with bar, line or area groups is drawn: the other groups on
  their axes, the pie over the plot area, ignoring the axes as PowerPoint does.
- SmartArt text sits in its own rectangle (`dsp:txXfrm`, with its rotation) instead of the
  shape's, and a SmartArt frame inside `mc:AlternateContent` draws from its stored drawing
  instead of the fallback picture when the drawing has shapes.

- Stock charts (`c:stockChart`) are drawn natively on slides, worksheets and in PDFs:
  high-low-close and open-high-low-close, high-low lines (`c:hiLowLines`), up and down bars
  (`c:upDownBars` with the `c:upBars` / `c:downBars` fills and outline), the series' own
  lines and markers (none with `a:ln/a:noFill`), and a volume column group combined with
  them on a secondary axis. `pptx` `set_chart_data` edits a stock chart's values; its
  series count stays fixed.
- SmartArt on slides draws from its stored drawing (`dsp:drawing`, found through the data
  part's `dsp:dataModelExt relId` or the slide's only `diagramDrawing` relationship) as
  plain shapes with the slide's presets, fills and text, instead of a stand-in. Its text
  is listed for find and copy but is never an edit target; the diagram is not laid out
  again, and a SmartArt without a stored drawing keeps its stand-in.

- Slides draw outer shadows (`a:outerShdw`: distance, direction, blur, colour with alpha,
  `sx`/`sy` with `algn`, `rotWithShape`) of shapes with a fill and of pictures, from the
  shape's own `a:effectLst` or the theme effect style named by `p:style/a:effectRef`; an
  empty `a:effectLst` turns the theme's shadow off. Skew, glow, soft edges, inner shadows,
  reflections, 3D and text shadows are not drawn.
- 91 more preset shapes on slides (34 names before, 125 now), from the OOXML preset definitions
  with their adjust values: stars (4 to 32 points) and pentagon to dodecagon; wedge
  callouts (rectangle, rounded, ellipse, cloud), the cloud, and the line callouts
  (`callout1..3`, `borderCallout1..3`, `accentCallout1..3`, `accentBorderCallout1..3`);
  arc, pie, chord, block arc, donut, the "no" symbol, brackets and braces; two- and
  four-way, notched, striped, U-turn, curved and circular arrows; heart, lightning bolt,
  sun, moon, smiley face, teardrop, frame, plaque, can, cube, folded corner, ribbons, waves,
  snipped and rounded rectangles; and 18 more flowchart shapes. Text sits in each preset's
  text rectangle (inside a star or a callout, not over the whole box).
- `pptx::table_grid`: row and column insert and delete that keep merged cells consistent
  (an insert inside a merge widens it; deleting a merge's first row or column moves its
  text to the next one). `pptx::table::insert_rows` and `delete_rows` use it, and copied
  rows no longer repeat PowerPoint's row ids (`a:extLst`).

- `zip_limits::Limits::VIEW` and `Limits::max_worksheet_bytes`: a reader that streams
  worksheets may let worksheet parts (`xl/worksheets/*.xml`) inflate past the 256 MB
  per-part cap, up to the 1 GB package limit. The entry count, every other part, the
  package total and the 200:1 ratio cap still apply. `Limits::DEFAULT` is unchanged
  (`max_worksheet_bytes: None`), so edit and save paths keep the per-part cap.
- `xlsx::view::ViewWorkbook::parsed_sheet_count`, `xlsx::view::MAX_PARSED_SHEETS` and
  `ViewWorkbook::with_sheet_sizes_at` (a resize already written to a file, read from it).

### Fixed

- Slide arcs (`a:arcTo` in custom geometry and presets) on an ellipse end at the requested
  angle; they used the parametric angle, which is right only on a circle.

### Changed

- Charts: what a chart part does not style follows the OOXML defaults, as PowerPoint and
  other readers draw parts written without Office 2013's explicit styling (python-pptx and
  other generators): text in `tx1` (was 65 % grey), chart and axis titles bold, every axis
  line and major gridline in Office's grey RGB(134, 134, 134) (value axes had no line and
  gridlines were 15 % grey), automatic markers cycling diamond, square, triangle… at 7 pt
  on line charts too (were 5 pt circles), and an axis spanning exactly a power of ten (a
  100 % stacked chart) in ten steps (`chart::nice_unit(1.0)` is 0.1, was 0.2). Parts that
  set these keep them. Against x2t on the synthetic chart decks the mean page score rises
  from 0.823 to 0.846.
- `.xlsb` structural edits on a workbook with pivot tables are saved (they were all refused):
  a row or column edit moves each pivot table's location (BrtBeginSXLocation: area, first
  header and data rows, first data column) and grows, shrinks or moves its cache source
  (BrtBeginPCDSRange); renaming the source sheet renames the source. Refused with
  `xlsb_structure_unsupported`: an edit that cuts a pivot table or its page fields, one that
  deletes all of a source, deleting the source sheet, and a source whose layout is not read.
  The `.xlsb` save gate checks the pivot parts against the original moved by the steps.
- An `.xlsb` row or column edit that leaves a sheet's records unchanged (rows inserted below
  every cell) keeps the sheet part and its binary index instead of rewriting them.
- `xlsx::view::ViewWorkbook::open` and `from_bytes` check packages against
  `Limits::VIEW`, so a sheet of a million rows opens for viewing.
  `from_bytes_with_limits` is unchanged.
- An open `xlsx::view::ViewWorkbook` keeps at most `MAX_PARSED_SHEETS` (3) parsed sheets,
  the most recently used; another sheet is parsed again on its next use. A view made by
  `ViewWorkbook::open` no longer holds the package: it reads parts from the file when
  needed and refuses to read once the file's length or modification time changes. Five
  sheets of 200,000 rows hold 168 MB after all are visited instead of 346 MB, and 0 MB
  instead of 67 MB right after opening (heap, counted).
- Less memory for an xlsx edit and its gate; the results are the same. On a 20,000-row
  sheet with one cell set, `edit::edit_xlsx_bytes` peaks at 92 MB instead of 180 MB and
  `gate::verify_xlsx_edit` at 109 MB instead of 416 MB (heap, counted):
  - `verifier::xml::parse` trims each element's attribute and child lists to their
    length, which halves the tree of a worksheet;
  - `verifier::model_xlsx::load` reads worksheet cells as the parser finishes them, without
    keeping a tree of the sheet's cells;
  - `zip_limits::read_all_limited` drops the spare capacity of each part it read;
  - the gate reads the reader pass and the two workbook models one after another instead of
    on three threads at once, and drops each package once its model is built;
  - the gate leaves out the cells of a sheet when they cannot differ: no structural edit,
    shared strings and styles byte-identical, the same sheet names on the same
    byte-identical part, and no cell of the sheet declared. Everything else about such a
    sheet is still compared.
- A workbook with an untouched worksheet past the 256 MB per-part cap can be edited, and
  its core properties updated, without inflating that part:
  - `verifier::package::Package` (and so `opc::Parts`, `xlsx::Workbook`,
    `core_props::stamp_author`) checks the entry count, the declared package total and the
    200:1 ratio of every entry when it opens, and a part's own size cap when it reads that
    part. Parts it never reads are copied raw on save, as before.
  - Recalculation is skipped (`RecalcStats::skipped`, as over its cell budget) when a sheet
    part is past the per-part cap, instead of failing.
  - `gate::verify_xlsx_edit` leaves out a worksheet part past the per-part cap whose entry
    is raw-identical in both packages, when nothing it compares could read that part
    differently (no structural step, same styles, shared strings the same or only appended
    with no cell of the part past the original list, same sheet names, nothing declared on
    the sheet, related parts byte-identical). Otherwise the edit is refused with
    `package_too_large`. An edit inside such a sheet is still refused with
    `package_too_large`.
  - `xlsx::view::ViewWorkbook::with_sheet_sizes` checks the package against
    `Limits::VIEW`, the same as opening the view.

### Fixed

- Formula evaluator: `TEXT` formats with the crate's number-format engine (`numfmt`), so
  date and time codes (`dd/mm/yyyy`, `ddd`, `mmmm`, `hh:mm:ss`, `AM/PM`, elapsed `[h]`,
  `[m]`, `[s]`, fractional seconds), literals, escapes and sections now give Excel's text
  instead of leaving the formula without a value. Codes render as en-US, with English
  month and day names unless the code carries a locale tag such as `[$-42A]`. A date code
  given a negative or too-large serial is `#VALUE!`; text that is not a number passes
  through. `xlsx::number_check` therefore compares such cells instead of listing them as
  unchecked.
- Formula evaluator: in `SUMIF(S)`, `COUNTIF(S)`, `AVERAGEIF(S)`, `MAXIFS` and `MINIFS`, a
  number criterion (`111`, `"111"`, `"=111"`, `"<>111"`) now treats a cell that holds
  numeric text (an account code stored as text) as its number, as Excel does: `=` matches it
  and `<>` excludes it. `<`, `<=`, `>` and `>=` still compare numbers only, and wildcards
  match text only. A criterion such as `"nan"` or `"inf"` stays text.
- Word layout: a VML WordArt shape (`v:textpath`, such as a classic watermark) no longer
  fills and outlines its box with its fill colour, which drew a solid bar across every
  page. Its text is now drawn as one line in the fill colour at the `v:fill` opacity,
  scaled to the box with `fitshape`/`fitpath` and turned by the `rotation` style.
- Word layout: a floating object larger than the page is no longer pinned to the page's
  top-left edge; it keeps its position (centred when centred). Objects that fit are still
  kept on the page.

### Tests

- `tests/perf_alloc.rs`: the regular allocation benches now have ceilings on peak heap
  bytes and allocation count (the measured value + 25 %), so an allocation regression
  fails `cargo test`. The large benches still only report.

### Documentation

- README rewritten around diagrams (at a glance, edit → gate → save, formats, architecture,
  roadmap); the full feature matrix moved to [docs/FEATURES.md](docs/FEATURES.md).
- ARCHITECTURE.md reorganised: a diagram and a summary per section, details folded,
  a new section on legacy binary formats (twin, save, binary gate), invariants with what
  enforces them.

## [0.1.0] - 2026-12-05

First release with code. The API is not stable yet: before 1.0 a minor release may break it
(see [docs/POLICY.md](docs/POLICY.md)). Stability per area is in the README feature matrix.

### Highlights

- **Gated in-place edits of xlsx, docx and pptx** (stable). JSON op batches change only the
  parts they must; every other zip entry is copied raw. A verification gate per format rejects
  any output that does not open, is inconsistent, or changes anything outside the declared
  scope. Word edits can be written as tracked changes under a caller-chosen author (default
  "AMBA"), and the gate checks that "accept all" equals the untracked result.
- **Legacy binary formats.** `.xls` and `.doc` are read, edited and saved back in their binary
  format behind a gate (preview); `.ppt` and `.xlsb` the same (experimental); `.ods` is read
  only. Password-protected `.xls`, `.doc` and `.ppt` are read and re-encrypted on save.
  Compound files (`cfb`) have a lenient reader, a writer and a strict validator.
- **Reading and viewing spreadsheets** (stable). Typed cell values (`xlsx::read`), a streaming
  viewer reader (`xlsx::view`), resolved styles, Excel number formats in en-US and vi-VN,
  conditional formats, and versioned binary tiles for canvas grids.
- **Layout, rendering and PDF** (preview). Shared text layout with Office metric fonts
  (bundled, feature `bundled-fonts`), display lists rendered to PNG or written as PDF with
  copyable text, links and outlines: Word pages, slides, printed sheets, native charts, and
  Markdown to docx or PDF.
- **Safe on hostile input.** `#![forbid(unsafe_code)]`; package size limits
  (`zip_limits::Limits`, errors start with `package_too_large`); fuzz targets for the readers;
  saved packages are byte-identical on every OS.
- **Integration guide** (`docs/INTEGRATING.md`) and four runnable examples: edit a sheet,
  tracked edit in a document, PDF export, legacy file round trip.

MSRV 1.89. Licensed MIT OR Apache-2.0; the bundled fonts keep their own license (SIL OFL 1.1).

The lists below record what was built before this release, in more detail.

### Changed

- Saved packages are byte-identical on every OS (zip entries record Unix as the creating system).
- CI costs less: `no-default-features` tests run on Linux only, the weekly run is limited to cargo-deny advisories and fuzzing, and changes to `*.md` or `docs/` alone skip CI.
- CI: actions pinned to commit SHAs; tests that need the bundled fonts are skipped without them. Clippy clean on the newest stable, the 200-page markdown timing check gets a 4x budget when `CI` is set, and a crate `.gitattributes` keeps text files LF on Windows checkouts (OSS-3a).
- amba-office: patched zip, quick-xml, calamine and lopdf; cargo deny passes without vulnerability exceptions. `zip` 9.9, `quick-xml` 0.42, `calamine` 0.39, `lopdf` 0.47 (and `rust_xlsxwriter` 0.105, which needs zip 9). MSRV 1.89, set by zip and calamine.
- amba-office builds and tests on its own, outside the AMBA repository (OSS-1): the OOXML verifier is a module (`verifier`, formerly the sibling crate `office-verify`), Noto Sans, Fira Mono and the neutral doc/deck templates ship in the crate, seven synthetic test files live in `tests/corpus`, and tests on third-party templates skip themselves when the AMBA corpus is absent. `zip` is built with `deflate` only (no zstd, bzip2, lzma or AES). `#![forbid(unsafe_code)]`. Stability labels in the README: stable, preview, experimental.
- `cfb` (BIN1): compound files ([MS-CFB]), the container of .xls, .doc and .ppt. `Compound::open` (lenient reader: sibling links in any order, v3 and v4 sectors, DIFAT, mini stream, bounded by `Limits`; cycles, chains and sizes outside the file are `CfbError`, never panics), `Writer` (v3, valid red-black directory in name order, `copy_of` keeps streams, CLSIDs, state bits and times), `validate` (strict structural report), `propset` (SummaryInformation: title, subject, author, keywords, comments, last author; codepages 1200, 65001, 1252). `xls::convert` now reads through it; the `cfb` crate is only a test reference.
- `display::pdf` (TASK-868): JPEG images are drawn: one- and three-component JPEGs are embedded unchanged (`DCTDecode`), CMYK ones decoded to RGB (before, every non-PNG image was skipped, so JPEG pictures of slides and sheets were missing from their PDFs); the raster decodes JPEG too. `docx_layout` keeps JPEG pictures as JPEG (scaled and re-encoded as JPEG only above 200 dpi at the size shown) instead of converting them to PNG. `PdfOptions::producer` defaults to `"AMBA Office"`.

### Added

- Tracked changes can carry a caller-chosen author (default "AMBA"): `edit_docx::edit_docx_bytes_as` and `edit_full_as` take `tracked_by: Option<&str>`, `DocScope::author` records it for the gate, and `gate_docx::check_author` validates it (non-empty, at most 255 characters, no control characters).
- Integration guide and four examples: edit a sheet, tracked edit in a document, PDF export, legacy file round trip (`docs/INTEGRATING.md`; `tests/examples_run.rs` runs the examples).
- Package size limits (part count, uncompressed size, compression ratio) for xlsx, docx and pptx, adjustable with `Limits` (`zip_limits`; also ods and xlsb). `open_with_limits` next to `open` on `Workbook`, `Deck`, `Document`, `Parts` and `Package`, `ViewWorkbook::from_bytes_with_limits`; errors start with `package_too_large` (OSS-3b).
- `doc` (BIN4): Word 97–2003 documents read into a docx package. `doc::convert` reads the FIB (Word 97 and later), the piece table (fast-saved and 8-bit pieces too), character and paragraph properties (fonts, sizes, bold, italic, underline, colours, highlight, spacing, indents, alignment, tabs, keep and widow control), styles with inheritance, sections (page size, margins, orientation, columns), tables (cell widths, merges, borders, shading) and lists (`numbering.xml`). Field results show as text; headers, notes, comments, pictures and tracked changes are listed in `Report::left`. Encrypted and Word 6/95 files are refused with stable codes; limits on pieces, sprms and nesting. Fuzz target `doc_read`.
- `xlsx::read` (TASK-901): typed cell values for programs that used calamine. `Workbook` (open, sheet names, 1904 flag) → `Sheet` (dimensions, merges, `cells()`, `cell()`, `display_text`) → `Cell { value, formula, source }` with `Value::{Empty, Number, Text, Bool, Error, DateTime(ExcelDateTime)}`; numbers in date or time formats are `DateTime`. Formulas without a cached result read `Empty` with `Source::Uncached`, or AMBA's evaluated value with `Formulas::Evaluated`. Cached reads parse one sheet at a time without caching it. Example `xlsx_diff` compares it with calamine cell by cell.
- `activity` (TASK-877): where an op batch lands, for following an agent's edits. `intent_xlsx`, `intent_docx`, `intent_pptx` (pure: sheet + A1 ranges, docx block spans, slides + shapes, with batch-internal shifts and renames), `resolve_docx` (heading/anchor/table/body → block span from the bytes), `applied_xlsx`, `applied_docx`, `applied_pptx` (from the gate scopes; `pptx_slide_ids` for the slide order), `whole_file`. Serde `Target` / `TargetSet` in camelCase with a closed `SummaryKey` list; sets merge, dedupe and cap at 20 targets.
- `display` (TASK-868): navigation on display lists: `DisplayList::links` (`Link { rect, target: LinkTarget::Uri | Anchor }`), `anchors` (named places) and `outline` (`OutlineEntry { level, title, y }`), with `DisplayListBuilder::link` (merges a continued rectangle), `anchor` and `outline`; not carried by the `AMBD` codec. `display::pdf` writes them as `/Link` annotations (`/URI` for `http:`, `https:`, `mailto:` only, percent-encoded to ASCII; `/Dest` to the anchor's page and top; unknown anchors and other schemes dropped) and as the document outline nested by level (`/PageMode /UseOutlines`); `PdfOptions::outline` / `with_outline_entry` add entries by page. Producers: `docx_layout` (hyperlinks from `w:hyperlink` `r:id`/`w:anchor` and `HYPERLINK` fields, bookmarks, headings as outline), `markdown` (external and `#slug` links, heading bookmarks with the app preview's slugs), `xlsx::print` (one entry per printed sheet; `PrintOptions::creation_date`), `pptx_layout::pdf` (one entry per slide: title or "Slide N"). `MarkdownOptions::with_creation_date`.
- `markdown` (TASK-866): Markdown (CommonMark + GFM tables, task lists, strikethrough) and plain text as a `.docx` package (`markdown_docx`), laid out pages (`markdown_pages`) and a PDF (`markdown_pdf`) through `docx_layout` and `display::pdf`: A4, 20 mm margins, Noto Sans body, Fira Mono code, Heading 1–6, nested lists, shaded code blocks, bordered tables with a repeated header row, pictures from a caller-supplied `ImageLoader` (placeholder otherwise), a `Page N of M` / `Trang N/M` footer. New dependency: `pulldown-cmark` 0.13 without default features.
- `pptx`: `Deck::keep_empty_placeholders` keeps the empty placeholders of slides the batch
  created (a person's "New Slide", TASK-860); by default they are still dropped at save.
- `docx`: layout ops for `document_edit` (TASK-849). `set_page` sets a section's page size
  (`A4`, `A5`, `Letter`, `Legal` or `{w_mm, h_mm}`), orientation and margins (only the
  given keys) and reports the resulting page in mm; `format_paragraphs` (alignment, spacing,
  line spacing, indents, keep/page-break flags) and `format_runs` (size with `szCs`, font,
  bold, italic, underline, colour; paragraph marks too, field codes untouched) take a
  `Target` (`block`, `blocks`, `heading` with its section, `body`); `insert_page_break`
  inserts a page-break paragraph before a block. Tracked: `w:sectPrChange`,
  `w:pPrChange`, `w:rPrChange`. `DocScope::page_setup` lets the gate accept new `w:pgSz` /
  `w:pgMar` of declared sections only.

- `chart`: native chart rendering. `parse` / `parse_xml` read a `c:chartSpace` into a
  `Chart` from its cached values (`c:numCache`, `c:strCache`, `c:numLit`, `c:strLit`; a
  `DataSource` may supply stored cells for parts without a cache), resolving colours and fonts
  with a `ChartTheme` (`OfficeTheme` built in). Bar and column (clustered, stacked, 100 %,
  gap and overlap), line (markers, smoothing, stacked), area, pie and doughnut, combinations
  on a secondary value axis; 3D bar, line, area and pie as 2D. Axes with Excel's automatic
  scale (`nice_scale`), fixed min/max/unit, reversed order, deleted axes, crossing, tick label
  position, number formats through `numfmt`, major gridlines and titles; chart title (also the
  automatic one), legend, data labels, manual plot layout. `draw` / `render` produce a
  display list; other types return `ChartError::Unsupported`.
- `xlsx::view::ViewWorkbook::sheet_charts`: the charts anchored on a worksheet with their
  anchors in grid pixels, drawn with the workbook theme (`WorkbookTheme`).
- `pptx_layout`: slides drawn as display lists (`layout_pptx` → `SlideDeck` with one
  `DisplayList`, title, notes and positioned text lines per slide). Placeholder inheritance
  across master, layout and slide; theme colours, colour transforms and fonts; backgrounds;
  preset and custom geometry; fills, outlines and arrowheads; groups, rotation and flips;
  pictures with crop; text with bullets, numbering and autofit; tables with table styles.
  Charts are drawn natively by `chart` when their type is supported; other charts and
  graphic frames draw their stored picture (`mc:AlternateContent`,
  `p:oleObj/p:pic`), else a stand-in at their frame (also in groups and placeholders): a light
  box with a chart glyph, "Chart: <title>" (`c:title` rich text or cached cell text, else the
  frame's name) and "Open in PowerPoint to view", in `SlideOptions::locale` (en, vi, ja, ko).

### Changed

- `text::FontLibrary`: the metric aliases (`DEFAULT_ALIASES`: Calibri → Carlito, Cambria →
  Caladea, Arial/Helvetica → Liberation Sans, Times New Roman/Times → Liberation Serif,
  Courier New/Courier → Liberation Mono) now win even when the original family is loaded
  (for example from `load_system_fonts`), so those families lay out the same on every machine;
  `set_alias` turns one into an ordinary alias, `set_metric_alias` adds one. New class aliases
  (`CLASS_ALIASES`, then `class_substitute` by name) send missing serif, sans-serif and
  monospace families (Georgia, .VnTime, Tahoma, Segoe UI, Consolas, …) to Liberation Serif,
  Sans or Mono instead of Noto Sans. Bundled faces win over system faces of the same family,
  and system faces are no longer per-character fallback (which could read every font file on
  the machine for one missing character).
- `text::ParagraphProps` gains `justify_shrink` (serde default 0): a justified line may shrink
  its spaces by that fraction to hold one more word. A line's height now comes from its runs'
  own fonts, not from a per-character fallback face (a Vietnamese letter that Caladea lacks no
  longer makes a Cambria line taller).
- `docx_layout` (TASK-820, page fidelity against ONLYOFFICE and Word's own page breaks): the
  space between two paragraphs is the larger of the first one's space after and the second
  one's space before (was their sum); in Word 2013+ documents (`compatibilityMode` ≥ 15)
  justified lines shrink their spaces by up to 20 %; a table row grows by the width of the
  border line above it (and the last row by its bottom line); rows whose paragraphs are all
  keep-with-next stay on one page with the next row and with a keep-with-next paragraph
  before the table; a page break followed only by its paragraph mark keeps the mark on the old
  page and the next paragraph starts the new page without its space before; an empty
  paragraph that only carries a section break takes no list number; the columns of a
  continuous section start level, below the space after the paragraph above the break.
  `docx_lines` example: `--y` prints each line's baseline.

### Fixed

- `chart` (TASK-808): axis ids are signed (`PlotGroup::axes`, `Axis::id`, `Axis::cross_axis`
  are `i64`). python-pptx writes negative ids (`-2068027336`), which were dropped, so every
  bar, line and area chart it made had no axes and was refused. A reference whose cache has no
  point counts as uncached; `needs_source` tells whether a part needs a `DataSource`, and
  `DataSource::preferred` lets the workbook a chart lives in win over a possibly stale cache.
  Slides read the chart's embedded workbook (`c:externalData`) for uncached series. Line and
  area category axes keep room for the first and last centred labels.
- `xlsx` `add_chart` writes `c:numCache` / `c:strCache` filled from the stored cells (text
  categories become a `c:strRef`); `pptx` caches created by `set_chart_data` always carry a
  `c:formatCode`. Example `slide_charts` reports how each chart of a deck is drawn.
- `docx_layout`: a continuous section after a page that carries footnotes starts on a new page
  (as ONLYOFFICE), and the ending section's columns are not balanced then.

### Added

- `xlsx::tile_text::encode_text_tile` (with `TextCell`, `TextGridSize`): tile v1 bytes for a
  plain text grid such as a CSV file, one default style and text cells carrying their General
  alignment, so a viewer shows delimited text with the worksheet tile decoder.

- **Documentation bar (D2)**: the crate builds with `#![deny(missing_docs)]` and
  `cargo doc --no-deps` is clean with `-D warnings`. Every public item outside `docx` and `layout`
  has rustdoc for outside readers (units, 0- vs 1-based rows and columns, JSON field names of
  ops, what an absent field means); `evaluator` has a module doc with a doc test. `docx` and
  `layout` are still exempt (`#[allow(missing_docs)]`) until their page layout work lands.
- **Examples** `read_workbook`, `edit_with_gate`, `render_tile` and `number_format_vi`, next to
  `text_layout` (text into a PNG); all use workbooks generated in code.
- The README feature matrix links each row to the tests (and example) that cover it.
- **CI for the standalone repository** (`.github/workflows/ci.yml`): rustfmt; Clippy with
  `-D warnings` for default, no-default and all features; tests on Linux, macOS and Windows
  with and without default features; rustdoc with `-D warnings` (allowed to fail until the
  documentation bar is met); an MSRV build; `cargo-deny` licences, advisories, bans and
  sources (`deny.toml`); `cargo-semver-checks` from 0.1; weekly and manual fuzzing.
- **MSRV 1.88** declared as `rust-version`; the reasons and the policy are in
  [docs/POLICY.md](docs/POLICY.md).
- **Fuzz targets** (`fuzz/`, cargo-fuzz): `package` (zip reader, OPC part store, xlsx, docx,
  pptx and the xlsx view reader), `xml_parts` (one XML part of a valid package replaced by
  the input) and `numfmt` (format codes and values), with a generated seed corpus.
  `tests/fuzz_seeds.rs` runs every harness over the seeds on stable.
- **Word page layout** (`docx_layout`): `layout_docx(bytes, &FontLibrary, &LayoutOptions)`
  (and `layout_document` for a `docx::Document` with unsaved edits) lays a `.docx` out into
  a `PagedDocument`: one `DisplayList` per page (page size in points), the place of every
  body paragraph (`ParagraphFragment`: page, box, character range; also hit regions as
  `Location::TextSpan`), the document map (`Heading`: level, list label, text, page, y) and
  the paragraph texts; `to_pdf` writes all pages. Covers style inheritance (document
  defaults, table, paragraph and character styles, theme fonts and colours), runs, spacing,
  line spacing, indents, alignment, tabs with leaders, paragraph shading and borders,
  multi-level and legal-style numbering with start overrides and bullets, sections (size,
  orientation, margins, section starts, page number restarts and formats), page breaks,
  keep with next, keep lines together, widow and orphan control, headers and footers
  (default, first, even) with `PAGE`/`NUMPAGES`/`SECTIONPAGES`, tables (grid, fixed and
  scaled widths, `gridSpan`, `vMerge`, borders, shading, table style header row and banding,
  repeated header rows, rows broken across pages) and inline pictures (W1a; W1b below).
  Deterministic; bounded by `LayoutOptions::max_pages`. `examples/docx_pages.rs` writes a
  PDF and PNGs of any `.docx`.
- **Word page layout, W1b** (`docx_layout`, no public API change): text columns (`w:cols`
  equal or explicit widths, space, separator line, column breaks, balanced columns before a
  continuous section, continuous sections as new column regions); footnotes at the page
  bottom below Word's separator, continued on the next page below the continuation
  separator, and endnotes at the document or section end, numbered by `footnotePr` /
  `endnotePr` (format, start, restart; `chicago` symbols); floating pictures and text boxes
  (`wp:anchor`, also in `mc:AlternateContent`) positioned relative to the page, margin,
  column or paragraph, with square and top-and-bottom wrapping, and drawn in front of or
  behind the text without wrapping; nested tables laid out at their cell's width; inline
  pictures on the baseline inside the line; `PAGE`, `NUMPAGES` and `SECTIONPAGES` in the
  body show real values. JPEG pictures are decoded (new dependency `image`, `jpeg` feature
  only) and stored as PNG at most 200 dpi at their shown size, so raster and PDF output draw
  them. A line feed inside `w:t` shows as a space. New example `docx_lines` prints each
  page's text lines as JSON.
- **Bundled metric-compatible fonts** (feature `bundled-fonts`, default on): Carlito
  (Calibri) and Caladea (Cambria), four faces each, unmodified, with their licences and a
  README in `fonts/` (`fonts::CARLITO_*_TTF`, `fonts::CALADEA_*_TTF`,
  `fonts::METRIC_COMPATIBLE_TTFS`). `text::FontLibrary::bundled` loads them after Noto Sans and
  Fira Mono (faces 2–9), so Calibri and Cambria resolve to real faces with real bold and
  italic instead of Noto Sans with synthetic styles.
- **Liberation Sans, Serif and Mono** (TASK-772, feature `bundled-fonts`): the metric twins
  of Arial, Times New Roman and Courier New, four faces each, unmodified, from the official
  2.1.5 release, with their licence (`fonts/Liberation-OFL.txt`, Reserved Font Names
  "Liberation", "Arimo", "Tinos", "Cousine") (`fonts::LIBERATION_*_TTF`). They are appended to
  `fonts::METRIC_COMPATIBLE_TTFS`, so `text::FontLibrary::bundled` loads them as faces 10–21
  and the existing face ids do not move. Arial and Helvetica, Times New Roman and Times, and
  Courier New and Courier now resolve to them with real bold and italic instead of Noto Sans;
  a loaded face of the requested family still wins. All three cover every precomposed
  Vietnamese letter. Wrapped text in these families is measured with them when sizing xlsx
  rows. Calibration against ONLYOFFICE with the Office fonts: identical line breaks 100 % for
  all three, mean line-width error 0.05 pt (Arial), 0.08 pt (Times New Roman), 0.02 pt
  (Courier New). Row heights for them still come from Excel's Calibri table (see
  `xlsx::view` autosize docs).
- **`text::RunStyle::kerning`** (default `false`): pair kerning is off unless asked for, as in
  Word. Calibration against ONLYOFFICE: identical line breaks 88.9 % → 94.4 % of paragraphs,
  mean line-width error 0.67 → 0.15 pt.
- **`xlsx::view::line_height_pt_for(family, size)`**: row heights from the font metrics for
  Calibri and Cambria up to 22 pt.
- **Example `text_calibration`**: docx paragraphs and our lines for `pnpm run fidelity:text`.
- **PDF output** (`display::pdf`): `render_pdf(pages, fonts, &PdfOptions)` writes one page
  per `DisplayList` (page size from the list) with every item kind: rectangles and paths
  (quadratics raised to cubics), strokes with width, cap, join, miter limit and dash, rect
  and path clips and transforms as balanced `q`/`Q`, opacity groups as transparency-group
  form XObjects with an `ExtGState` alpha, PNG images (once per document, alpha soft mask,
  crop). Glyph runs are real text: Type 0 / `CIDFontType2` fonts with TrueType subsets
  (`allsorts`; the variable Noto Sans instanced at `wght`), exact glyph positions, a
  ToUnicode map aligned from the run's text (one CID per glyph and text; separate mark
  glyphs folded into their base letter), `/ActualText` where the map cannot reproduce a run,
  and the raster's synthetic bold and italic. `PdfOptions` sets title, producer, creator,
  language and an optional creation date; output is deterministic. Invalid lists are refused.
  `examples/display_pdf.rs`. New dependencies (already in the host's tree): `lopdf` 0.34
  (MIT) and `allsorts-azul` 0.17 (Apache-2.0).
- **Locations** (`location`): `Location::{Cells, Page, TextSpan, Slide}`, a host-agnostic
  place in a document (sheet + A1 range, page, paragraph character span, slide + optional
  shape id), with serde (`kind` tag, camelCase) and `cells` / `cell` / `cell_range` helpers.
- **Grid hit testing** (`xlsx::view`): `SheetLayout::grid` → `SheetGrid` (CSS pixels as a
  canvas grid draws them: sizes, hidden rows and columns, padding, headers, frozen panes,
  merges), `SheetGrid::hit` / `SheetLayout::hit` → `SheetHit::{Cell, RowHeader, ColHeader,
  Corner}`, `SheetLayout::cell_at`, plus `row_height_px` (columns use `col_width_px` and the
  layout's `default_col_width_px`). A shared case
  table (`tests/fixtures/sheet_hit_cases.json`) keeps it identical to the host's TS geometry.
- **Display list hit regions** (`display`): `HitRegion`, `DisplayListBuilder::region(rect,
  location)` and `DisplayList::hit(x, y)` (topmost region). `AMBD` version 2 adds a regions
  section; lists without regions still encode as version 1 byte for byte, and `decode` reads
  both (`tests/fixtures/display_v2.bin`). `codec::VERSION` is now 2 (newest readable);
  `codec::VERSION_1` is the version written without regions.
- **Crate extraction.** The office engine became a library crate with no dependency on any
  application framework: the OPC part store, the in-place edit engines for xlsx, docx and pptx,
  their verification gates, layout estimates, the formula evaluator, A1 references and the
  typed op tables.
- **xlsx view reader** (`xlsx::view`): `ViewWorkbook::open` / `from_bytes`, lazily parsed
  sheets through a streaming `quick-xml` pass into a sparse cell store, cached formula results,
  shared formulas expanded per cell on characters (safe for non-ASCII text), style index per
  cell, merges, column widths, row heights, hidden rows and columns, frozen panes, gridlines,
  dimension / used / value ranges, the 1904 date system, inline, `str`, `e`, `b` and `d` cell
  types, `_xHHHH_` escapes. `ViewSheet::tile` returns a window of cells and layout.
- **Colours** (`color`): `Rgba`, theme colours with tint, the indexed palette with
  `<indexedColors>` overrides.
- **Number formats** (`numfmt`): `NumFormat::parse` / `format`, `builtin_code`, locales
  `en-US` and `vi-VN`. General, up to four sections, conditions, colours, literals, `_x` and
  `*x`, `0 # ?` placeholders, thousands and scaling commas, percent, scientific and engineering
  notation, fractions, dates and times including elapsed time and sub-seconds, 1900 and 1904
  date systems, locale and currency tags such as `[$-42A]` and `[$₫-42A]`.
- **Resolved styles** (`xlsx::style_table`): `StyleTable` resolves every `cellXfs` entry into
  a `CellStyle` (font, fill, border, alignment, number format) with colours as RGBA,
  differential formats (`dxfs`), and `format_cell`.
- **Conditional formats** (`xlsx::cond_format`): `cellIs` rules with every operator and simple
  `expression` rules are evaluated; colour scales, data bars, icon sets and `x14` rules are
  parsed and marked unsupported. `matching_dxfs` honours priority and `stopIfTrue`.
- **Cell painting** (`xlsx::paint`): `paint_cell` returns the display text and the effective
  style of a cell with conditional formats applied. `ViewWorkbook::style_table` caches a table
  per locale.
- **Binary tiles** (`xlsx::tile_codec`): tile format version 1 (little-endian header, string
  table, resolved style table, cells, merges, sizes), `encode_tile` and `decode_tile`, with a
  golden file under `tests/fixtures/`.
- **Text layout engine** (`text`): `FontLibrary` with bundled Noto Sans and Fira Mono, an
  Office alias table and per-character fallback; shaping with `rustybuzz`; UAX #14 line
  breaking; tabs with leaders, alignment and justification, line spacing, super/subscript,
  underline, strike-through and highlight; glyph spans for canvas and raster; hit testing and
  carets; a PNG renderer for checks.
- **Display lists** (`display`): `DisplayList` (filled and stroked rectangles and paths, glyph
  runs with their source text, images with crop, clip / transform / opacity-group stack, font
  and image resource tables), `DisplayListBuilder` with resource deduplication and
  `paragraph` / `paragraphs` to emit text engine output, `render_png` / `render_pixmap` /
  `paint` with `tiny-skia`, and the binary format `AMBD` version 1 (`encode` / `decode`,
  specified in `display::codec`, golden file under `tests/fixtures/`). Example
  `examples/display_list.rs`. `text::render_png` draws through a display list.
- Project files: README, dual MIT / Apache-2.0 licence, contributing guide (DCO), code of
  conduct, security policy, architecture overview, versioning and MSRV policy, issue and pull
  request templates.

### Changed

- Text runs are shaped without the font's `kern` feature by default (see `RunStyle::kerning`);
  line widths change slightly (the Noto Sans English golden: 233.18 → 234.06 pt).
- Automatic row heights: Calibri and Cambria up to 22 pt now come from the fonts' win metrics
  (same values as Excel's table at its sizes, 15 pt Calibri → 19.5 pt instead of the
  interpolated 20.25 pt; Cambria 11 pt → 14.25 pt); wrapped Calibri and Cambria text is
  measured with the bundled faces instead of estimated.

- **Excel row heights and column widths in `xlsx::view`** (TASK-766). Rows without
  `customHeight` take Excel's automatic height when the sheet loads: the tallest line height
  of their non-empty cells' fonts (`line_height_pt`, Excel's Calibri row heights, 11 pt →
  15 pt, 14 pt → 18.75 pt, 18 pt → 23.25 pt), and rows with no stored `ht` also grow for
  wrapped text (estimated line count). Custom heights, `ht="0"`, hidden rows, `zeroHeight`
  sheets and merges across rows are kept; `RowMeta::fitted` marks a computed height. Without
  `defaultRowHeight` the default row is the default font's line height. The default column
  is now a stored width (`DEFAULT_COL_WIDTH` 9.140625 = 64 px instead of 8.43 = 59 px),
  `baseColWidth` follows Excel's rule (`width_from_base_col_width`: `base × 7 + 5` px rounded
  up to a multiple of 8), and `col_width_px`, `MAX_DIGIT_WIDTH_PX`,
  `ViewSheet::default_col_width_px` and `SheetLayout::default_col_width_px` (additive JSON
  field `defaultColWidthPx`) give viewers the pixels. Rules and approximations are documented
  in `xlsx/view/autosize.rs`. The tile format is unchanged (golden fixture values updated).
- **vi-VN month names** (`numfmt`): January is "Tháng Giêng" as in Windows and Excel, not
  "Tháng Một". All 12 long and short months and the 7 long and short days are tested and agree
  with ONLYOFFICE `x2t` at LCID 1066.

## [0.0.0] - 2026-11-07

### Added

- Name reservation on crates.io. The published package contains no code.

[Unreleased]: https://github.com/ltdangkhoa/amba-office/compare/v0.13.1...HEAD
[0.13.1]: https://github.com/ltdangkhoa/amba-office/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.12.1...v0.13.0
[0.12.1]: https://github.com/ltdangkhoa/amba-office/compare/v0.12.0...v0.12.1
[0.12.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.10.2...v0.11.0
[0.10.2]: https://github.com/ltdangkhoa/amba-office/compare/v0.10.1...v0.10.2
[0.10.1]: https://github.com/ltdangkhoa/amba-office/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.7.2...v0.8.0
[0.7.2]: https://github.com/ltdangkhoa/amba-office/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/ltdangkhoa/amba-office/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.5.0...v0.7.0
[0.5.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ltdangkhoa/amba-office/compare/v0.0.0...v0.1.0
[0.0.0]: https://github.com/ltdangkhoa/amba-office/releases/tag/v0.0.0
