# Changelog

All notable changes to `amba-office` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a
minor version may break the API; see [docs/POLICY.md](docs/POLICY.md).

## [Unreleased]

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

[Unreleased]: https://github.com/ltdangkhoa/amba-office/compare/v0.8.0...HEAD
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
