# Changelog

All notable changes to `amba-office-session` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this crate
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may break the API.

## [Unreleased]

### Added

- `SlideInfo::unreadable`: the file has no slide there that can be read; it is shown empty.
- Filters by dates: `FilterAction::Set { dates }` takes whole years, months and days.
- Filters by colour: `FilterValues::fills` and `inks` list the colours of a column, `FilterAction::Color` filters by one.
- Filters by icon: `FilterValues::icons` and `FilterAction::Icon`.
- `FilterAction::ClearAll`, `Reapply` and `CellValue`: a filter is cleared whole, applied again, and set by what a cell shows.
- `Session::document_pdf` makes a PDF of a document, page for page as its viewer shows it.
- `SheetInfo::values_wait`: the workbook is calculated by hand and formulas may show an old value until `Op::Calculate`.
- `Session::hide_lines` hides rows or columns, or shows them again with the size they had. Rows that a filter hides
  stay hidden; when there are only those it is refused with `filtered_rows`.
- `plan_sort::sort_op_by` sorts by several columns, each by its values or by a colour its cells show, a conditional format's
  too. `plan_sort::sort_colors` lists the colours of a column.
- `plan_number_text`: numbers that are stored as text become numbers, or are noted in the file as meant so.
- `plan_cond_formats`: the conditional formats of a sheet in the order in which they count, with their values and formulas as
  typed in a locale, and the change of them as an edit.
- `plan_validation`: the data validation of a cell as it is typed in a locale, and the change of it as an edit.
  `Session::cell_rule` reads it, and `Session::cell_allows` checks what is typed against it.
- `plan_names`: the defined names of a workbook as they are typed in a locale, and the change of one as edits.
- `Session::copy_as_ods` saves a `.csv` or `.tsv` file as a new `.ods` file.
- `plan_charts`: a new chart of selected cells. Its series, their names and their categories are read from the cells as Excel does.

### Changed

- **Breaking:** `filter_values` lists the cells with dates in `FilterValues::days`, a day once, no longer in `items`.
- **Breaking:** `FilterAction::Set` has the new field `dates`.
- `Session::resize` that hides a row or shows it again also calculates the formulas with `SUBTOTAL` or `AGGREGATE`.
- Typing in a workbook whose sheets read each other, or that asks for the time, no longer calculates and writes all of it.

### Fixed

- On Windows a file could seem to be missing for a moment while another write replaced it, and an edit was refused with
  `NotFound`. It is looked for again.
- The numbers of a file's writes, `seq` of `SessionEvent`, go on after a write that makes the file through a path such as `a/../b.xlsx`
  or a link to its folder, and on Windows after one during which the system did not answer for the file. They began again at 1.

## [0.4.0] - 2026-12-28

### Breaking

- Needs `amba-office` 0.13, whose types are in this API: update both together.
- `csv_view::CsvView` is `delimited::DelimitedView` of the engine. Its `open` takes the bytes of a file and `ViewOptions`.

### Added

- CSV and TSV files are edited: `edit_text` sets and clears cells, replaces, and inserts and deletes rows and columns;
  `edit_cells` and `undo` take such files too. Only the fields that change are written.
- `read_text_as` reads one with a chosen encoding or delimiter until it is closed, `text_format` tells how it is read,
  `convert_text` saves it in another encoding, and `set_legacy_text_encoding` names the encoding of files that are not
  UTF-8. How a file is read is part of its version: a write made on another reading is a conflict.
- `copy_as_xlsx` takes `.csv` and `.tsv` files. `CopyOptions::with_numbers` says by whose signs their numbers and dates
  are read; codes with leading zeros stay text.

## [0.3.0] - 2026-12-27

### Breaking

- PDF output, the older formats and files with a password are now the features `pdf`, `legacy` and `encryption`, all on by
  default. **A host with `default-features = false` names those it wants**; before, it had the three without asking.
- Needs `amba-office` 0.12, whose types are in this API: update both together.

### Added

- A build without one of the three features is smaller and has the same functions. What needs the feature is refused, and the
  file stays as it is: PDF output with the code `pdf_not_in_build`; `.xls`, `.xlsb`, `.doc` and `.ppt` with
  `legacy_not_in_build`; a protected `.xlsx`, `.docx`, `.pptx` or `.xlsb` with `encryption_not_in_build`. A protected file is
  still recognised, and is not written over by one without a password unless the person agreed. `left_out()` names the
  features a build is without.
- Limits on what a file holds, none by default: `Limits::document_xml_bytes` (code `document_too_large`),
  `document_pages` (`document_too_long`), `deck_slides` (`deck_too_long`), and `read_time`, after which a read for a viewer
  ends (`read_timeout`). `SessionError::Invalid` has the numbers in `over`, also for `too_large`.
- `Session::cancel_reads` ends the reads of a file whose viewer is gone, those of background threads too. They answer
  `SessionError::Cancelled` and leave nothing in a cache. `close` does not do it by itself. Writes, what they read, and a PDF
  that is being made go on to their end.
- `Session::with_workbook` reads something from a workbook as one read that `cancel_reads` and `read_time` end.
- `Session::deck_layout_first` answers with the first slides of a deck (`DeckLayout::partial` is set) while a thread draws the
  rest, as `document_layout` does with pages.
- `pdf` has the options of a PDF, and `unlock` the types `Format`, `Key` and `Limits`, under the same names in every build.

## [0.2.0] - 2026-12-27

### Breaking

- The readers of a deck take a `DeckLocale`: a language, and the signs of the numbers on its charts. A `&str` still
  goes in.

### Added

- Features `bundled-fonts` and `fallback-fonts`, both on by default: those of `amba-office`, which this crate always
  brought in. Without them a program is about 9 MB smaller, and the host adds faces itself.
- `CellEdit` and `PasteCell` have a field `numbers`: the signs a text was typed with, when they are not those of the
  call's locale. `None` reads it by the call's locale, and JSON without it is taken as before.
- `CellEdit::pasted`: the text was pasted. **A host that writes a paste as edits must set it**, else `454,800` pasted under
  Vietnamese signs is 454.8, as if it were typed.
- Encrypted `.xlsx`, `.docx`, `.pptx` and `.xlsb` open once `unlock::try_password` has their password, and are saved
  with it. Files, undo copies and temporary files are never written decrypted. A locked one is
  `OpenError::LockedPackage`, code `package_encrypted`.
- `unlock::try_password_with` takes limits and a token that cancels it, `unlock::header_id` names what
  `unlock::forget` forgets.
- `unlock::relock` encrypts an edited package for the file it came from, for a host that writes files itself.
- `WriteMeta::unprotected`: the person agreed that what is written has no password.
- `NewRevision::protected` and `RevisionStore::takes_protected_content`.
- `unlock::has_chosen_password`: the file has a password, and not the default one of a workbook, which opens
  without a question.

### Changed

- The decimal comma of a formula typed with `;` goes by the signs of the `Locale` or of the edit, no longer by the
  language: `=IF(A1;1,5;2)` typed on an English page with the signs `1.234,5` is stored as `IF(A1,1.5,2)`.
- **A typed number is read by the signs of the `Locale`**: with Vietnamese signs `12,345` is 12.345 (before 12345) and
  `1.234` is 1234 (as before). What an edit gives back for the undo is written with the signs it was read with. See the
  changelog of `amba-office`.
- Numbers in the JSON of an agent, and what it is given to read, are the same bytes under every locale.
- Needs the `amba-office` of the same release.
- `unlock::is_protected` is true for an encrypted package too, and `unlock::plain` decrypts it. It is also true for
  an `.xls`, `.doc` or `.ppt` whose encryption is not read, or that is damaged behind the place that says that it
  is encrypted.
- A file written from another one (`write_from`, `write_document_from`, `write_deck_from`) gets the password of
  that one if it is an encrypted package.
- **No write takes a password off unasked.** One that would is refused, code `crypto_copy_unprotected`, until
  `WriteMeta::unprotected` says that this is wanted. This is new for `Session::replace`, when the file that is
  there has a password and the new bytes have none; for `write_from` and `write_document_from` over such a file
  or from an older protected one; and for an edit of an older protected file under the name of a newer one.
  The default password of a workbook counts as none. A copy of such a workbook in a newer format needs no agreement
  any more either.
- The store gets a neutral summary and no cells for a file with a password, unless it answers `true` in
  `takes_protected_content`: they are decrypted text of the file.
- `unlock::key_for` refuses an encrypted package, code `package_key`. It answered `None`, as for a file without a
  password.
- An encrypted file is reported as `package_encrypted`, whatever its name. An `.xlsb` was `xlsb_encrypted` and a
  `.pptx` was `ppt_encrypted`: a host that shows a text for these codes needs one for the new code.

## [0.1.1] - 2026-12-26

### Fixed

- A write on a version whose file another program changed without changing its time and size, as
  two saves within one step of the file system's clock do, is a `SessionError::Conflict` when the
  session read or wrote that version. It went through before. Of a package the list of its parts
  with their checksums is compared, of any other file the whole content.
- An `.ods` with more cells than can be read is refused with the code `ods_too_large`. It opened without its last
  cells or sheets, and a copy as `.xlsx` did not have them either.

- **A formula typed or pasted with `;` between its arguments is stored with `,`**, as the format asks. The file
  got the `;` before, which other programs report as damage. In Vietnamese a comma in a number of such a formula is
  the decimal sign; it had no result before:

  | Typed | In the file before | Now |
  |---|---|---|
  | `=IF(A1>1;2;3)` | `IF(A1>1;2;3)` | `IF(A1>1,2,3)` |
  | `=IF(A1;1,5;2)` in Vietnamese | `IF(A1;1,5;2)` | `IF(A1,1.5,2)` |
  | `=A1*1,5` in Vietnamese | `A1*1,5` | `A1*1.5` |
  | `=A1*(1+0,5)` in Vietnamese | `A1*(1+0,5)` | `A1*(1+0.5)` |
  | `=ROUND(1,5)` | `ROUND(1,5)` | the same: two arguments |

  A formula that a file already has with `;` is stored right when its cell is written again: typed, pasted or replaced.
  Until then it stays as it is. Formulas in operations, as an agent writes them, are not touched.
- A number copied from a cell and pasted into one with the text format (`@`) is the text that was copied, as a typed one
  is. It became a number.

### Changed

- Needs `amba-office` 0.10.1, for its bounds on damaged files of the older formats.

## [0.1.0] - 2026-12-26

The first version.

### Added

- `Session`, the files a person has open: views of them, edits, undo and events, with one lock per
  file and atomic writes. A write says which version of the file it was made for (`Precondition`),
  and a file that changed meanwhile is a `SessionError::Conflict` instead of a lost change.
- The ports an app implements: `FontSource`, `RevisionStore`, `BusyGuard` and `EventSink`.
  `NoRevisions` is the store of an app that keeps no history.
- Spreadsheets: geometry, tiles, charts, find, list validation and spills; cells typed into a grid,
  operations, and `plan_and_apply`, which plans on the view a person saw and writes in one go.
- `Session::workbook`, the workbook as `amba_office` reads it, for what no other call answers, and
  `Session::change_drawing` for a picture, shape, group or chart that moves, goes or gets a link.
- The plans for it: paste and cut, the fill handle, clearing, rows, columns and cells that come and
  go, sheet tabs, formats and sizes, sorting, filters, tables, pivot tables, charts, pictures and
  shapes, notes and links, find and replace.
- Whole sheets and files: the filter of a very large sheet, the check of saved numbers, the
  cleaning of a bloated file, the figures of a selection, print preview and PDF.
- Text documents: `document_layout`, `document_page` and `document_update` for a viewer,
  `document_page_with_links`, `document_step` and `document_hit` for an editor, and the edits of a
  page view. Text typed in one go is one step to undo.
- `Session::typed_lines`, the lines of a paragraph while somebody types in it, before the file has the text.
- Slide decks: their drawing, and the edits of slides, text, pictures, tables, charts and shapes.
  `deck_layout_with_lines` has the text lines of the slides for an editor.
- `Limits`: the largest files that are opened, how many stay open, and how long a write waits for another one.
- On Windows a write waits for another program that has the file open, as long as
  `Limits::owner_wait` says, and is then `SessionError::Busy`. What that program saved is kept.
  `Holder::is_another_program` tells this case from another write or an agent. Opening a file that
  such a program lets nobody read is refused in the same way.
- `atomic_write`, which replaces a file in one step, for the files an app writes without a session.
- Older and protected files: `.xls`, `.xlsb`, `.ods`, `.doc`, `.ppt`, CSV and TSV, copies in the newer
  types, and files with a password for as long as the app runs.
