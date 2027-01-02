# Changelog

All notable changes to `amba-office-render` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this package
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may break the API. Changes up to 0.3.0 are in the
[changelog of the crate](https://github.com/ltdangkhoa/amba-office/blob/main/CHANGELOG.md).

## [Unreleased]

### Added

- `SheetLayoutJson.valuesWait`: the workbook is calculated by hand and formulas may show an old value.
- `FrameInput.editing`: the cell being typed in, whose text `paintFrame` leaves out.
- `createHideLines`, with `hideLinesMenu`, `hideLinesKey` and `showChange`: hide and show rows and columns from the menu of their
  headers and with Ctrl+9 and Ctrl+0. The transport has the optional `hideLines`.
- Numbers that are stored as text: `isNumberText` tells them, `FrameInput.numberTextMarks` marks them with a green corner, and
  `createNumberText` turns them into numbers or ignores them. The transport has the optional `numberText`.
- `createSortRange` sorts by several columns: `SortSpec.then`, and `SortDialog.maxKeys` for the dialog. It needs the optional
  `sortLevels` of the transport.
- `createSortRange` sorts by a colour of the fills or the texts: `color` of `SortSpec` and `SortKey`, and `colors`, which asks the
  optional `readSortColors` of the transport what a column offers.
- Filters by a part of a text: the kind `text` of `filterRuleDraft` and `filterRuleOf` with `FILTER_TEXT_OPS`, and the mode
  `between` for numbers and dates.
- Filters by dates: `FilterValues.days` lists the days of a column, `filterDateGroups` turns ticked days into whole years, months
  and days, and `apply` takes them as its fourth argument. **Dates are no longer in `FilterValues.items`**: a page with a filter
  list of its own shows `days` too. The open filter has `checkedDays`.
- Filters by colour: `FilterValues.fills` and `inks`, `FilterColumn.color`, and `applyColor` of `createAutoFilter`, which sends the new
  kind `color` of `FilterAction`.
- Filters by the icon of a conditional format: `FilterValues.icons`, `FilterColumn.icon`, and `applyIcon` of `createAutoFilter`, which
  sends the new kind `icon` of `FilterAction`.
- Conditional formats: `createCondFormat` reads and changes the rules of a sheet, and `newCondDraft`, `condDraftOf` and `condKindOf` are
  the form of one. The transport has the optional `condFormats` and `editCondFormats`. `ICON_SETS` and `paintGraphic` draw the icons.
- Data validation: `createDataValidation` reads the rule of a cell and gives a range another one or none. `createListValidation` checks
  typed values against rules of every kind and has the input message of the active cell in its state (`message`); its option
  `defaultMessage` is told whether the value was refused by a list. The transport has the optional `readCellRule`, `cellAllows` and
  `setValidation`.
- Defined names: `createDefinedNames` reads the names of a workbook and adds, changes or deletes one; `findName`, `nameOfCells`,
  `typedPlace` and `canBeName` are for a name box. The transport has the optional `readNames` and `editName`. With the option `names`,
  `createFormulaHintList` offers them in a formula, and a formula name may have letters of every language.
- `TileCell.bar`: the data bar of a cell that has an icon too, drawn under it.
- `createAutoFilter` has `clearAll`, `reapply` and `filterByCell`, with an entry each in `menu()`, and sends the new kinds
  `clearAll`, `reapply` and `cellValue` of `FilterAction`. **A transport that reads the kinds itself must know them.** New label
  keys: `canvas_filter_by_cell`, `canvas_filter_reapply`, `canvas_filter_clear_all`; new notices: `canvas_filter_reapplied`,
  `canvas_filter_all_cleared`.
- `FUNCTION_CATALOG` describes the 93 functions that the crate calculates from its next version on.
- `Axis.anyHidden`: whether a stretch of rows or columns has a hidden one.
- `TableEdit.takeBack`: a table gives back the columns it took by itself, with the names they were given.

### Changed

- `paintDisplayList` makes an opacity layer no larger than what is drawn on it and uses it again for the next group; a group of one
  shape or picture needs none. `createLayer` is called with such sizes, and a layer needs `clearRect`.
- A sheet zoomed out paints much faster: text too small to read is a line in its place, and cells that are not loaded are painted as
  one area.

### Fixed

- A small file can no longer take gigabytes with its pictures. Their size is read before they are decoded (`pictureSize`): one of more
  than 210 million pixels is left out, one of more than 32 million is kept smaller, and so are those of a page with more than
  64 million together. `decodePicture` decodes one, and an `ImageDecoder` is told the size to keep as its third argument.
- `PageViewer` shows a page whose pictures take longer than 150 ms without them, and paints it again when they are there.
- Thousands of merges as high as the sheet no longer hold up the grid or fill the memory: only their rows in view are read.

## [0.6.1] - 2026-12-28
- New charts: `createChartCreate` draws a chart of the selected cells with one undo step, `chartPlace` says where it lies. The transport
  has the optional `addChart`.

### Fixed

- `gridHtml` writes one `<col span>` for neighbouring columns of one width, and no widths when more than 1,000 would be left:
  the time WebKit takes for a copy grows with the square of their number, over five seconds for a whole row.

## [0.6.0] - 2026-12-27

### Breaking

- `EditOpsMenuKey` has one key more, `fmt_underline`: the cell menu of `EditOps` has underline (`fmt-underline`) beside bold
  and italic. A host that draws this menu needs a label for it, and gives `underline` in `format.current()` for the check mark.

### Added

- `TileClientOptions.inUse`: cells in use beside those on screen, such as a selection or an open edit. Their tiles are not evicted.

### Fixed

- The tile client goes back to its budget when tiles leave the screen, not only when the next one arrives.
- AutoFit of a column in a sheet larger than the tile budget left out rows that were evicted meanwhile. It measures the
  column block by block now.
- Cell text of the grid is drawn right in every script: Arabic and Hebrew joined and in their order (a cell reads from
  right to left when its first character that is not a blank is a right-to-left one), Thai, Khmer, Myanmar and the Indic
  scripts with their letters whole, and an emoji made of several as one picture, also in wrapped and stacked text. Widths,
  alignment and underlines are of what is drawn. Latin text, digits and Vietnamese stay where they were.
- `clusters` gives extended grapheme clusters: an emoji with its parts, a flag, a Thai letter with its vowel.
- A cell with a very long text no longer stops the page. Of a long line only the part on screen is measured and drawn,
  and wrapping takes time by the length of the text. Lines of a wrapped cell out of view are not drawn.
- A cell aligned `fill`, or a number format with `*x`, over a very wide merged cell no longer takes gigabytes: only the copies
  on screen are drawn. At a small zoom, or with characters without width, it no longer repeats once per pixel.
- `expandFill` and `hashes` return at most about 16,000 repeated characters.

## [0.5.0] - 2026-12-27

### Breaking

- Where a host gives or gets a `locale`, its type is `OfficeLocale`: a tag as before, or
  `{ language, numbers }`. The editors hand it to the transport as the host gave it; a transport passes it
  on to the engine as it is, which reads both.
- `SpreadsheetCellInput.numbers`, `PasteCell.numbers` and `EditStep.cells[].numbers`, optional: the signs a text was typed
  with, when they are not today's. **A transport must send `numbers` on to the session**: without it
  a redo after the signs changed can write another number.
- `OwedCellText.numbers` and `KeptText.numbers`: a host that keeps such texts keeps the signs with them.

### Added

- `FUNCTION_CATALOG` describes 76 more functions, those the crate calculates from its next version on. Four of
  them, `NA`, `NOW`, `PI` and `TODAY`, take no argument: their `args` is empty.
- `FnEntry.rank`, optional: common functions such as `SUM`, `IF` and `VLOOKUP` come first in the suggestions,
  the others in the order of the alphabet.
- `NumberLocale`, `OfficeLocale`, `NUMBERS_EN_US`, `NUMBERS_VI_VN`, `numbersOf`, `languageOf`, `sameNumbers`,
  `shortDateOf`, `plainNumberText`, `groupedNumberText` and `readTyped`, the reader the engine has too: one table of cases
  is read by the tests of both.
- `WorkbookTidyOptions.locale` and a second argument of `tidyBytes`, optional: the numbers of a tidy with the person's signs.
- `CellEditor.writes(text)`: whether the open editor, committed, would write what `text` says with today's signs.
- `rememberText` takes an `OfficeLocale` too, and knows a text by the signs of it.
- `GridCopy.id`, `newCopyId()` and `GridHtmlInput.copy`: the name that the HTML of a copy carries. **A host that calls `gridHtml`
  and `rememberCopy` itself gives both the same name**: `gridHtml` no longer finds it by the `refs` of the copy, as 0.4.1 did. Without
  a name such HTML is taken for the grid's own only until something else is copied or the window is left.
- `GridCopy.cells` and `shownCell`: a copy of several ranges keeps the values of its cells.
- `storedFormula`: a typed formula with `;` between its arguments in the form of the file, as the engine does it.
  `CellEditor.input` gives that form.

### Changed

- A pasted HTML table cell with `white-space: pre` in its own style keeps its tabs, blanks and line breaks.
- **A number is shown for editing, typed and read with the person's signs**: 12.345 opens as `12,345` in Vietnamese (before
  `12.345`), and `12,345` typed there is 12.345 (before 12345). Use it with the engine of the same release.
- Statistics, filter rules, value lists and the short date follow those signs, not the language of the page.
  A host that gives a tag alone sees the signs of Vietnamese for `vi`, and those of US English for every other one.
  Pass `numbers` for others.
- `rawValue(ref, locale?)` writes a number with the person's signs: "Copy values only" of 12.345 is `12,345` in
  Vietnamese (before `12.345`, which is 12345 there). Without a locale it has a point as before.

### Deprecated

- `editedInput` gives its text back and `CellEditor.typedOver` does nothing: a text has one reading now.

## [0.4.1] - 2026-12-26

### Fixed

- A cell copied in another program, whose text is that of the last copy in the grid, is pasted as what it is: its number
  and format come from its own HTML. `12,345` for 12345 was pasted as 12.345 when the grid had copied that before.
  The HTML that `gridHtml` writes for the copy of `rememberCopy` carries a name for it, and `recallCopy` and `ownCopyFor` take the clipboard's HTML as a second
  argument.
- `rememberText(text, locale)`, for a number copied out of a formula: a paste of the very same text is that number and guesses
  nothing. `amba-office-vue` 0.3.1 calls it.
- The statistics of a selection have the signs that cells have: `1,234.5` in every language but Vietnamese. With `de` they
  were German, beside cells in US English.

## [0.4.0] - 2026-12-26

### Added

- `CHANGELOG.md` in both packages.
- `SpreadsheetCellInput.plain`, `RawCell.plain`, `RawCell.error`, `previousPlain` of a written cell and
  `EditStep.cells[].beforePlain`, all optional. A host sends `plain` and `error` on to the session as they
  came, else a formula it undoes to is read as typed and an error as a text.
- `CellActions.waiting`, `onWaiting` and `restore` (`CellWaiting`), and the same in
  `useSheetCellActions`: the text that is typed in the boxes of cells and not saved, for a host that
  keeps it when the view closes. Each entry says what it was typed for: the cell, the file's version
  (`fileVersion`) and what stood there. Text for which one of them is another one now goes to `onLost`,
  to be copied, and into no box; a note that is in the sheet exactly once is followed to its new cell.
- A notice for notes and links that cannot be read (`canvas_notes_unread`): nothing is saved
  over a note that the box did not show.
- The box of a cell's note or link keeps what is typed for its own cell. `CellActions.typing`
  takes the fields after every input (`typing` of `NoteDialog`), `dialog.typed` gives them back, and
  `CellActions.forget` drops them when another file is shown.
- A formula cell can say that the value it shows may be out of date
  (`ViewSheet::is_outdated`, `DecodedTile::outdated`, `TileCell.amba.outdated`). The value stays; the
  grid marks it with the amber triangle of `computedMarks`, and `useSheetComputedNote` explains it. New texts for a host: `canvas_amba_outdated`,
  `canvas_amba_outdated_tip`. The tile format keeps its number: an older renderer shows the value
  without a mark. In a workbook that asks to be calculated when it is opened (`fullCalcOnLoad`, set
  by every edit), marked are the formulas the evaluator cannot calculate, the array formulas and data
  tables it leaves as saved, with all cells they fill, the formulas stored for one value where it is not
  certain what they take from a range, and those that read one of them, also through
  other sheets and when their own value was computed because the file has none. A formula that reads a
  sheet that cannot be read is marked too. Beyond 8 MB of other sheets cells stay without a mark.
- `PasteCell.raw` and `PasteBlockCell.raw`, the number a copied cell has. A host writes it as it
  is; `value` is what the cell shows. HTML gives it where it names the number (`x:num`,
  `data-sheets-value`).
- `editedInput`, and the `locale` option of `createCellEditor` and `useSheetEditor`: the decimal
  point of a number that is edited stays one in Vietnamese. `CellEditor.typedOver` says that the next
  input takes the place of the whole draft, `CellEditor.input` what a commit writes.
- `wholeCalls`, the calls of a host with half emoji left out of every text in their
  arguments, for a host that builds its own editor or tools; `wholeText` and `wholeValue` do it for a
  text and for data, and `cutText` shortens a text without making a half.
- `decodeTextLines` and `splitPageWithLines` read the text lines of a page.
- Parts for a host that builds a grid of its own: `createTileClient` asks for the tiles a
  view needs and keeps them in a `BudgetLru`, a cache with a limit in bytes (`estimateTileBytes`);
  `prefetchPlan`, `TileMotion` and `warmOrder` say which tiles to load ahead. `ScrollAccumulator`,
  `normalizeWheel` and `innerScrollTakes` are for scrolling, `anchoredScroll`, `clientToView`, `viewToClient`,
  `wheelZoom`, `stepPct`, `clampPct` and `ZOOM_PRESETS` for the zoom. `GridPerfSink` hears of each
  frame, tile and request, for measuring.
- `writePlace` and `cellsPlace` keep the sheet and the state of the file a command was chosen on, for a host's
  own tool that writes later, as after a question. `placeHolds` says whether the write may still go there, and
  `placeLostKey` why not.
- Pivot refusals in the user's language. A refusal, a listed pivot and a panel may carry a
  `code` and `params` beside the host's text; `pivotRefusalText` words them, and the pivot tools do
  with their new option `refusalText`. `PIVOT_REFUSALS` has the codes, the same as the crate's
  `schema/pivot-refusals.v1.json`. Without a code, or with an unknown one, the host's text is shown.
- `createPivotFields` takes `fileMark`, and `useSheetPivotFields` gives it: a change
  of the field panel that waited (its pause, or held changes) while someone else changed the file is
  refused with `canvas_edit_conflict` and the panel is read again. Changes that were held stay in the
  panel, as far as their fields still exist, for the next update (`keepFields`).
- A change of the pivot field panel made while another tool's write was being saved
  was refused as a conflict, which also ended the undo steps. It waits for that write now (option
  `saving` of `createPivotFields`), and an undo pressed meanwhile waits for the change. A change
  refused because the file is read-only for now says so.
- A sort that changes nothing in the file says so (`canvas_sort_in_order`) and adds no
  undo step. A host answers such a sort with the file version it was sent. `SortNoticeKey`,
  `SheetTextKey` and `sheetMessages` have the new key, so a full translation needs it.
- Optional fields of `paintFrame`'s `FrameInput`, each off when not set.
  `showFormulas`: formula view, cells with a formula show it left-aligned in place of their
  value. `computedMarks`: a corner triangle on the cells whose value the crate computed because
  the file stored none (`TileCell.amba`), blue when computed, amber when it could not be; the
  painter draws no text for it, a host that explains it brings its own. `drawing`: the selected
  picture, shape or chart, outlined with eight handles under the frozen-pane lines and the
  headers (also `paintSelectedDrawing`).
- `autofitTextWidth(measure, font, text)` and `autofitRef(ref)`, the text width and
  the text for a column AutoFit that the painter never answers with `####`: the wider of
  Excel's layout and the screen's, with `_x` and `?` blanks at their characters' widths.
- Exports for hosts that drive the canvas themselves: `gridCellText`,
  `DEFAULT_TILE_STYLE`, the tile format's names and flags (`BORDER_STYLES`, `H_ALIGN`,
  `V_ALIGN`, `UNDERLINES`, `PATTERNS`, `CELL_*`, `TILE_FLAG_*`) and the types `TileGraphic`,
  `TileMerge`, `TilePattern`, `GridBox`, `GridRegion`, `GridContext`.
- For a host whose grid goes away with texts typed in it (`createCellEditor`,
  `useSheetEditor`): `leave(on)` keeps every text that is not written out of its cell and writes
  nothing over a change another writer made since the cell was opened, `owed()` lists the texts the
  file does not have, `forget()` gives them up. `createEditHistory` has `outsideChanges()` and the
  option `closed`.
- A write that lands on another sheet than the one shown, and its undo and redo, say
  so at the end of their notice ("Undone · on sheet Jan"), or alone when there is none. The view
  stays where it is. New: `canvas_on_sheet` in `SheetTextKey`, `noteSheet` and `noticeSheet` of
  `useSheetNotice`, `onWritten` of `createEditHistory`, and `EditStep.wide` for a step that is about
  the whole workbook.

### Changed

- **Breaking: Some calls of `notify` have new keys.** A host with a full table of texts, or a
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
- A number that fits its cell by Excel's whole-pixel widths but not by the screen's
  (a high-density screen or a zoom) is drawn glyph by glyph on Excel's positions, inside the
  cell's padding, and its `*x` fill is left out. Before, it was drawn at the screen's widths and
  its start could be cut off. `GridViewer` draws such numbers a little differently; at one
  device pixel per CSS pixel nothing changes.
- Looking up the merges of a whole-column range stops at the last merge instead of
  walking to the last row; the answer is the same.
- `beginCut` of the paste flow ends the cut before it when a cut is pressed and marks the
  cells once their copy is made; `markCut` marks nothing when the grid's own copy is not one of
  exactly these cells. The option `copying` lets a paste wait for a copy that is still being made.
  `clipboardGeneration` tells whether something else may have changed the clipboard.
- `clipboardLacksCopy`, `clipboardTookCopy`, `clipboardTextWanted` and `ownCopyFor` keep a
  copy that the clipboard did not take usable for a paste in the grid. `gridWrite` leaves out only the
  write it starts; another write of the page while that one is not answered counts as a change.

### Fixed

- The box of a cell's note showed the text typed for one cell on the cell it was opened on
  next, and Save wrote it there; opened after the link box it was empty, and Save deleted the note.
  Save, Reply and Resolve dropped what was typed in the box's other field.
- In Vietnamese, `12345` is not accepted for a list item with the digits `12.345` in a text cell,
  and `1,5` typed over a write that is still under way is a number. `CellRef.was` is the cell of the file
  under such a write.
- `listVerdict`, `listIndexOf` and `settleTruncated` take the locale and compare numbers by
  value too.
- A font name cut to 31 characters could end in half an emoji. It is cut before it.
- A click, a selection and the text of a page follow right-to-left text whose glyphs stand
  where they are drawn: its places grow from left to right with the text, as those of its line do.
  `graphemePlaces` gives them, a room for every letter also where the canvas font is narrower than the
  engine's or has other glyphs.
- A typed cell whose write is refused (another writer changed the file, it is busy, the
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
- Enter replaced another writer's value without a word when that had been read while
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
- A text typed while another cell was being written was in the formula bar but not in
  its cell until its turn came. It is shown at once, through the `preview` of `createCellEditor`, and
  goes when it is refused. A formula shows its old value until it is written, as before. The text
  being written stays with its cell when another program moves the rows, or goes while its cell is not
  known; it stood in the old place until the answer. `EditHistory.write` takes the caller's preview.
- An undo pressed while a write ran that turned out to change nothing (rows already in
  order, for example) took the step before it. It takes none now, as after a refused write.
- While a committed value was still being checked, the undo button took the step before
  that value, arrows and commands (⌘B, ⌘C, Alt+↓) were dropped, and in the formula bar every other
  key went into the value or was lost. They all belong to the next cell now, and undo is about the
  value being checked. Other edits are refused with the busy notice until the check has answered:
  `EditHistoryState.waiting` is true then. A second Enter or Tab counts as the next cell's key too,
  as after a pause; one held down waits for the check. `goesOn` is false for Esc, a modifier alone
  and a repeated Enter or Tab, and true for every other key. New: `EditHistory.asking`, the prop `checking` of `FormulaBar` (every key goes to
  the host) and `onBarKey` of `useSheetShell`.
- Alt+↓ pressed while the cell's list rule was still being read, right after the cell
  was selected, moved the selection instead of opening the list. It waits for the rule now. An
  open list stays open when a write of this session gives the file a new version. It closes when
  another writer changed the file, when cells were moved, or when the marked item is gone. New
  options of `createListValidation`: `fileMark` and `cellsMoved`, and `noList` (what Alt+↓ does when
  the cell turns out to have no rule).
- A column width or row height that waited for the check of a typed value was sent
  together with that value, and one of the two was refused as a conflict. It goes after it now.
- An undo pressed while a paste, a sort, a format, a size or a row insert was being saved
  took the step before it, and a redo put back an older one. Undo and redo now choose their step
  once no write is running or waiting and the last one has recorded its own. A writer records its
  step as soon as `EditHistory.send` answers, before it waits for anything else. An undo still
  waiting when the grid closes, or when the host calls `clearHistory` for another file, does nothing.
- An undo pressed while a paste was reading the clipboard, or while a new column width
  waited for another write, took the step before them. It waits for them now, and does nothing when
  the paste wrote nothing. New: `EditHistory.hold`, and the optional `hold` of `EditWriter`.
- A clipboard that never answered would have stopped undo and every further paste. A hold
  ends by itself after `IDLE_WAIT_MS`. A paste gives up shortly before, says that the clipboard could
  not be read, and does not write an answer that comes later.
- A cut stayed when its own cells got other content: a value typed into them, a clear,
  a fill, a replace, a merge, or the undo of one. The next paste then moved the old content and
  emptied what was typed. The cut ends now, with its notice (`canvas_cut_dropped`); an edit elsewhere
  or a format alone does not end it. New: `EditStep.changes`, which a host that records steps of its
  own sets too, and the second argument of `cellsMoved`, the cells asked about. A replace of all
  counts as a change of every cell it searched.
- A table's header or total row turned on or off moves cells, and did not say so: a
  cut, an open dialog or the format painter kept the old place. Tables that are created, resized,
  filled, grown or turned into a range say which cells they changed (option `tables` of
  `createTableEdit`).
- An open comment or link box wrote on the old place after rows, columns or cells were
  inserted, deleted or sorted, or such a step was undone. It now stays open with its text, says
  that the cells have moved, and writes nothing. `EditHistory.sheetNow` counts from `cellsMoved()`
  and answers null for a sheet whose cells moved; `names` of `createCellActions` takes the two.
- After another writer changed the file, the second Save of an open comment or link box
  wrote on the old place. Every Save of that box is refused now, and its text stays to be copied.
- The dialog for a new pivot table kept its range after its cells had moved. Its OK now
  makes no pivot table then, and says so (option `cellsMoved` of `createPivotCreate`).
- An undo pressed while the table row that Tab asked for was refused took an earlier step.
- Delete on a drawing within half a second after the arrow keys moved it, or moved another
  one, wrote that move afterwards, on whichever drawing then had its index. A move of the deleted
  drawing is dropped, one of another drawing is written first. Arrow keys on a second drawing no
  longer drop the first one's move.
- An undo pressed within half a second after the arrow keys moved a drawing took the step
  before that move. It waits for the move and undoes it, when the `writer` given to
  `createDrawingEdit` has `hold`.
- An undo pressed while typed cells waited to be written took an earlier, good step when
  the last of them was refused. It now takes only a step written after the refused one, else
  nothing. A commit given to `queueCommit` may answer `"refused"` (new type `CommitResult`).
- An edit chosen while a write was being saved was dropped without a word: a second
  paste, a fill, the format painter, a sort, a row inserted, a sheet added and others. Each now says
  so once (`canvas_edit_busy_notice`); a held key does not repeat it (optional `repeat` on the
  keys). Typed cells and column widths still wait for their turn and are written.
- A cut, an open sort dialog, a filter's popover and the armed format painter kept
  pointing at the same place after rows, columns or cells were inserted, deleted, sorted or moved in
  the same session, or such a step was undone: a paste could then empty the wrong cells. They let go
  at that step, with a notice (`canvas_cut_dropped`, `canvas_cells_moved`). New: `EditStep.moves`,
  `EditHistory.cellsMoved`, the option `cellsMoved`, and `cellsChanged` on `createPasteFlow`,
  `createSortRange`, `createAutoFilter` and `createCellFormat`, which a host calls when cells moved
  (the Vue parts do). A full translation needs the two new texts.
- Comments, links, paste, fill, sizes, moved drawings, tables that grow with what is
  typed, table menus, new pivot tables and the tidy go to the sheet they were chosen on too. The
  boxes for insert and delete cells and for a custom number format act on what is selected at their
  OK, and close when another sheet is shown. An open comment or link box follows its sheet when that
  is renamed (option `names`). A host that passes the file's state (`fileMark`, in the package's Vue
  parts the editor's `outsideChanges`) also has these writes refused, with a notice, after someone
  else changed the file; without it only the sheet is kept. `notify` of fill, sizes and charts and
  `pinned` of `createChartEdit` are new. A table range typed with the name of another sheet is
  refused.
- A sort, a filter, a replace and the table commands that ask first write to the
  sheet they were chosen on, also when another sheet is shown before the question or dialog is
  answered. When another file is shown by then, or someone else changed the file, nothing is written
  and the notice `canvas_edit_conflict` says so. `createSortRange`, `createAutoFilter`,
  `createCellReplace` and `createTableEdit` take an optional `fileMark` for it.
- Delete with several ranges selected emptied one cell when the last range was a
  single cell. It now empties every range as one undo step, and is refused when any of them is part
  of a spill (`createSpillGuard`'s `clear.selections`).
- An input method did not get the first letter typed on a selected cell, so a word
  whose first letter it changes came out wrong ("dd" stayed "dd"). The focused grid was no text
  field, and input methods work only in one. The cell editor's field now stays mounted, holds the
  grid's focus and becomes the editor when text arrives. For hosts: `document.activeElement` is
  that field, inside the scroller, instead of the scroller. New: `standbyKey`, `standbyIgnores`,
  `editorStandbyStyle`.
- Text typed while the value before it was still being checked (`validate`) was
  lost. The next key, composition or press on another cell now leaves that check: the editor goes
  to the next cell, and the checked text is written, in turn, once it is allowed. Refused, failed
  or not answered within 30 seconds, it goes back into its cell. New on the cell editor:
  `leaveCheck`, `checkOf`; `goesOn` tells which keys leave a check. New on the list validation:
  `follow`; its alert is not shown over the next cell, and a rule that cannot be read in time
  keeps the text in its cell with a notice instead of waiting for ever.
- Keys pressed while a cell was being saved were dropped. The next cell now opens
  at once and is written after the one before it, with its own undo step (Delete too). During a
  write that can move cells the editor stays closed and says so (`canvas_edit_busy_notice`). A
  text that waited and could not be written goes back into its cell. After a conflict no waiting
  text is written: another program may have moved its cell, so all of them come back one by one.
  New: `queueCommit`, `stopped`, `conflicts`, `layoutBehind`, `replaying`, `EditHistoryState.commits` and
  `EditHistoryState.waiting` (typed cells wait: refuse other edits) in `createEditHistory`; `file`,
  `select` and `notify` in `CellEditorOptions`; `reopenKept`, `dropKept` and
  `CellEditorState.kept` in `createCellEditor`.
- An undo or redo pressed while another one was being written repeated that step and
  skipped the one before it. Each press now takes the next step.
- Quick writes no longer conflict with each other, or clear the undo steps, when the
  reload of an earlier one lands after a later one.
- A field of the pivot field panel that groups another one (Years over Date), taken out and
  put back before the change was written, was sent without its grouping and refused with
  `group_field`. It keeps its saved grouping now.
- In Chromium browsers a text run's letter spacing stayed on for the runs painted
  after it when the canvas state had just been saved, so their text drew too wide.
