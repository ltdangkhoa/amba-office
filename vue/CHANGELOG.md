# Changelog

All notable changes to `amba-office-vue` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this package
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may break the API. Changes up to 0.2.0 are in the
[changelog of the crate](https://github.com/ltdangkhoa/amba-office/blob/main/CHANGELOG.md).

## [Unreleased]

Needs the next `amba-office-tauri` for the editors of `amba-office-vue/tauri`: update both together.

### Added

- `amba-office-vue/tauri`: `newFile("xlsx" | "docx" | "pptx", name)` asks the person where, makes an empty file there and opens it.
- `amba-office-vue/tauri`: `.doc` and `.ppt` files open in the editors for documents and slides. An edit they cannot hold
  offers a `.docx` or `.pptx` copy.
- `amba-office-vue/tauri`: a picture from a file is put into a document or a slide, and takes the place of another one on a
  slide.
- `amba-office-vue/tauri`: documents and decks are saved as a PDF, a deck with or without the pages of its notes.
- `WordEditor`: `pdf-export`, `exporting-pdf` and the event `exportPdf`, as `SlideEditor` has them.
- `amba-office-vue/tauri`: after a save repaired a damaged `.doc` or `.ppt` file, a notice says so, as for an `.xls`.
- `amba-office-vue/tauri`: a file of Word 95, Excel 95, PowerPoint 95 or older says so and what to do, in place of "damaged".
- `amba-office-vue/tauri`: a `.csv` or `.tsv` file is saved as a new `.ods` file, beside the `.xlsx` copy. New text: `text_copy_ods`.
- Sheets: rows and columns are hidden and shown again from the menu of their headers, and with Ctrl+9 and Ctrl+0 (with Shift to
  show them; ⌃ on a Mac), one undo step each. In a file that can be edited Ctrl+0 no longer sets the zoom to 100% on Windows
  and Linux; ⌘0 on a Mac still does. A host of its own gives `edit.hideLines` and uses `useSheetHideLines`. New texts:
  `canvas_menu_hide`, `canvas_menu_unhide_rows`, `canvas_menu_unhide_cols`, `canvas_unhide_filtered`.
- Sheets: a number that is stored as text has a green corner, and the menu of the cells turns it into a number or ignores it, one
  undo step each. A host of its own sets `numberTextMarks` of the shell, gives `edit.numberText` and uses `useSheetNumberText`.
  New texts: `canvas_menu_number_convert`, `canvas_menu_number_ignore`.
- Sheets: "Sort…" sorts by several columns, each with its order, up to 64. `SortDialog` offers them when its port has `maxKeys`
  over 1, and then gives `then` to `confirm`; a host of its own gives `edit.sortLevels`. New texts: `sort_then_by`,
  `sort_add_level`, `sort_remove_level`.
- Sheets: "Sort…" also sorts by a colour of the fills or the texts, on top or at the bottom, where the port of `SortDialog`
  has `colors`; a host of its own gives `edit.readSortColors`. New texts: `sort_color_top`, `sort_color_bottom`.
- Sheets: a filter's list offers the icons of conditional formats, where its port has `applyIcon` and `drawIcon`. New texts:
  `filter_icon`, `filter_icon_n`.
- Sheets: the bubble of a cell's note no longer lies over the open list of a filter.
- Sheets: the filter list shows dates by year, month and day. `FilterPopover` has the optional prop `checkedDays` and gives the
  ticked days as the fourth argument of `ok`. New texts: `filter_date_open`, `filter_date_close`.
- Sheets: the filter list offers the colours of a column, of the fills and of the texts. `FilterPopover` has the optional prop
  `colors` and the event `color`. New texts: `filter_color_fill`, `filter_color_text`, `filter_color_none`, `filter_color_auto`.
- Sheets: "Conditional formatting" in the tab Home makes rules by value, text, date, duplicates, rank, average or formula, colour
  scales, data bars and icons, and "Manage rules" changes, moves and deletes those of the sheet, one undo step each. A host of its own
  gives `edit.condFormats` and `edit.editCondFormats`, uses `useSheetCondFormat` and shows `CondFormatDialog`, both of
  `amba-office-vue/sheet`. New texts: all that begin with `cf_`.
- Sheets: "Data validation" in the tab Data sets what the selected cells may hold: whole numbers, numbers, lists, dates, times, text
  lengths or a formula, with a message for the cell and one for a value that is not allowed. What is typed is checked against rules of
  every kind, before only against lists, and `SheetValidationList` shows the input message of the selected cell. A host of its own gives
  `edit.readCellRule`, `edit.cellAllows` and `edit.setValidation`, uses `useSheetDataValidation` and shows `DataValidationDialog`. New
  texts: all that begin with `dv_`, and `canvas_validation_refused`.
- Sheets: new charts. "Chart" in the tab Insert draws one of 15 types of the selected cells, or of the filled cells around one cell, and
  selects it. A host of its own gives `edit.addChart`, and `ranges` to `useSheetDrawings`. New text: `canvas_chart_insert`.
- Sheets: defined names. The name box shows the name of the selected cells, lists the names, goes to a typed name or range, and gives
  the selected cells a new name. "Names" in the tab Data lists them with what they stand for, and adds, changes and deletes them, one
  undo step each; formulas follow a changed name. Names are offered while a formula is typed. A host of its own gives `edit.readNames`
  and `edit.editName`, passes what `useSheetNames` returns as the tool `names` of the shell, and shows `NameManagerDialog`. New texts:
  all that begin with `nm_`, `formula_bar_name_go` and `canvas_name_no_cells`.
- Sheets: a text column has "Text filters…" (contains, begins with, ends with and their opposites), and number and date filters
  have "Between". The menu of the cells filters by the cell's value, applies the filter again and clears all of it, one undo step
  each. `FilterRuleModel` has the optional `textOps`. New texts: `filter_text`, `filter_mode_between`, `filter_rule_from`,
  `filter_rule_to`, `filter_rule_wildcards`, `filter_op_begins`, `filter_op_ends`, `filter_op_contains` and the three with
  `not_`; `canvas_filter_by_cell`, `canvas_filter_reapply`, `canvas_filter_reapplied`, `canvas_filter_clear_all` and
  `canvas_filter_all_cleared`.
- Sheets: in a workbook that is set to manual calculation the footer says when values are not calculated yet, and F9 or its
  button calculates them, as an undo step of its own. A host of its own gives `edit.calculate` and `valuesWait` in the layout. New texts:
  `canvas_calculate`, `canvas_calculate_tip`, `canvas_values_wait`.
- Sheets: when a table takes the column beside it for a value typed or pasted there, a notice says which column, with a button
  that leaves it out again and keeps the value, also after more was typed. New texts: `canvas_table_grown` and
  `canvas_table_grown_undo`.

### Fixed

- A small file can no longer take gigabytes with its pictures: very large ones are kept smaller, and one of more than 210 million
  pixels is left out.
- A Word document with thousands of comments no longer hangs: beyond 200 threads, the margin has only the cards near the view in the page.
- Find in a document or a deck with very many matches no longer hangs: a page marks at most 2,000, the ones around the current match.
  The count, the steps and Replace all still take every match.
- Slides: a slide that cannot be read is shown empty, with a notice, and the slides after it keep their numbers. New text:
  `slides_unreadable`.
- Enter on the Cancel button of the "Sort…" dialog sorted. It presses the button now.
- While a cell was typed over, its old text still showed beside and under the editor where it ran over the cells next to it.

## [0.6.0] - 2026-12-28

What a host changes is in [Moving to 0.13](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#moving-to-013).
Needs `amba-office-tauri` 0.2 for the editors of `amba-office-vue/tauri`: update both together.

### Added

- `amba-office-vue/tauri`: `.csv` and `.tsv` files are edited: values, rows and columns, pasting, replace, undo. A button in the
  footer (test id `text-format`) shows the delimiter and the encoding, reads the file another way, saves it in another
  encoding, and saves a copy as `.xlsx`. [Guide](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md#csv-and-tsv-files).
- Sheets: the slot `footer-file`, at the right end of the footer, also in a viewer.

### Changed

- Sheets: `fill`, `previewFill` and `putCells` of the port may be left out; the editor then has no fill handle.

### Fixed

- Slides: a slide gone to while an undo or a redo is written stays the one shown. The view went back to the slide of the
  undone text.

## [0.5.1] - 2026-12-28

### Fixed

- Slides: the arrow beside "Export PDF" lay 2 px over the button, so a click at its right edge opened the options.
- Sheets, `viewer`: the grid could not be reached with Tab, and a screen reader was not told the cell. Now it can, Tab goes on to
  the app's next control instead of the next cell, and the cell and its text are announced.
- Sheets: copying a very wide range no longer holds up WebKit, with `amba-office-render` 0.6.1.
- Toolbar: the first frame of a sheet came about 17 ms later than in 0.4, as the toolbar was a size container. It has the
  classes `narrow` (640 px and less) and `tight` (480 px and less) now.
- Word and slides: Redo went on and off with every key typed, which drew the toolbar again each time and made typing slower
  (95th percentile 20 to 22 ms instead of 15 ms).

## [0.5.0] - 2026-12-27

What a host changes is in [Moving to 0.12](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#moving-to-012).

### Breaking

- Needs `amba-office-render` 0.6: update both together.
- Word: the two bars over the pages are one toolbar with the tabs Home, Insert, Page, View, and Table while the caret is in a
  table. The controls keep their test ids; those of the tabs that are not open are in the page and hidden. The test id
  `office-format-bar` is the row under the tabs now, or `word-view-bar` for a file that cannot be edited; the bar of each tab is
  `tool-bar-<tab>`.
- Slides: the bar over the slides is such a toolbar too, with Home, Insert, Slide, View, and Shape and Table with the
  selection. The text format commands are in Home, and grey while no text is being typed. The bar that floated over the text
  and the Insert menu are gone; what was in that menu is in the Insert tab under its old test ids.
- One [?] at the right end of the tabs (test id `tool-tabs-help`) has the help of the open tab and of the editor. It replaces
  those of the Word and slide editors, and with the new `SheetToolbar` the one in the formula row.
- Test ids that are gone: `slide-format-bar`, `slides-insert`, `slides-insert-menu`, `slides-insert-off`, `slides-help`; `fb-help`
  in the Word and slide editors; `canvas-edit-help` with `SheetToolbar`. Classes that are gone: `wpv-toolbar`, `wpv-sep`,
  `sdv-toolbar`, `sdv-sep`, `sdv-off`, `slide-format-bar` and `sim-*`.
- In context menus an entry that can be chosen, such as bold, has the role `menuitemcheckbox` and `aria-checked`. It was a
  `menuitem` like the others.
- `WordMessages`, `SlideMessages` and `SheetMessages` have more keys, for a host that brings all texts: `word_review_markup`;
  `slides_insert_table_rows`, `slides_insert_table_cols`, `slides_table_help`; and four with `sheet_tool_`. `slides_fmt_label`
  is gone. `OfficeMessages` has new keys with `tool_`, which are shown in English where a language lacks them.

### Added

- **`amba-office-vue/tauri`, editors for an app with the plugin `amba-office-tauri`** ([guide](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md)):
  - `OfficeEditor` takes a file path and shows the editor of the file, which is loaded when it is needed. It saves, asks for a
    password, notices the changes of other programs and closes the file. Its texts are in English, Vietnamese, Japanese and Korean.
  - `mountOffice(element, props)` is the same editor for a page without Vue.
  - `guardWindow()` keeps the window open while something is not saved.
  - `toolbar` hides, moves and adds commands for each kind of file. `viewer` only shows the file.
  - A file over a limit of the app, or of a kind that the plugin was built without, is named as such.
  - The stylesheet of this entry is `dist/tauri.css`. It alone needs `@tauri-apps/api`, an optional peer dependency.
  - A small app with it, with Vue and without, is
    [`examples/tauri-editor`](https://github.com/ltdangkhoa/amba-office/tree/main/examples/tauri-editor).
- `viewer`, an option of the three ports: the file is only shown, without any bar, and no call that writes is made.
  `{ navigator: true }` keeps the sheet tabs, the slide strip or the side panel. [Guide](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#viewer).
- `view`, a handle on every editor for an app with bars of its own: zoom, sheets or pages or slides, and find, with `onChange`.
- `OfficeToolTabs`, a toolbar with tabs, and `ToolbarSetup`, with which a host hides, moves and adds commands by id. The Word
  and slide editors take it as `toolbar` of their ports.
- Sheets: `useSheetTools` and `SheetToolbar`, a toolbar with the tabs Home, Insert, Data and View, and Chart with a chart
  selected. `toolbar` of the shell's port changes it. A bar of the host's own keeps working.
- Sheets: `--ao-sheet-*` variables for the headers, lines and selection of the grid. Without them it looks as before.
- Slides: buttons for undo and redo, for new, duplicate, delete and move of slides, for the layout, and for what the
  right-click menus of a shape and a table have.
- Slides: a long deck shows its first slides while the rest is read, for a host that offers `firstSlides` among its `SlideReads`.
  The deck is edited once all slides are there.
- Word: buttons for undo and redo, for footnote, endnote and comment, and for the usual edits of a table.
- Format bar: `fold` of a control says what goes into the "more" menu first, `testid` replaces its test id, a `custom` control can
  bring its `component`, a menu's option its `testid`, and `required: true` takes "Automatic" out of a colour control. With
  `named` the "more" menu is a list with the names of the commands.
- `provideOfficeI18n` takes its messages also as a ref or a getter, for texts that are loaded later.
- `systemKeys(text)`: a text with the Mac's signs (`⌘Z`, `⌥⌘M`) as the person's own system names the keys (`Ctrl+Z`, `Ctrl+Alt+M`).

### Changed

- The editors hold less memory in the page, most of all with `viewer`. Nothing looks different.
  - Word: a page taller than the window has a canvas only for what is seen and a part above and below. All canvases of the
    pages have 24 megapixels at most, or twice the window where that is more. Pages of Letter size at 200 % in a window of
    1200 × 800 on a screen of ratio 2 take 14 megapixels instead of 55.
  - Word and slides: decoded pictures of pages that are not on screen are kept up to 24 megapixels, those seen last.
  - Slides: decoded slides are kept up to 64 MB. One that went is asked for again when the view comes near it.
  - Sheets: about 32 MB of cells are kept, 16 MB with `viewer`; it was 64 MB. Cells on screen, a selection of up to 10,000 cells
    and those around a text that is not written stay. `useSheetGrid` takes `viewing` and `inUse` for this.
  - A closed sheet lets go of what it painted last and of its measured texts.
- Texts, tooltips and right-click menus name the keys of the person's own system: ⌘C on a Mac, Ctrl+C elsewhere. Many said ⌘
  everywhere. This goes for a host's own texts too, where they come from `provideOfficeI18n` or the ports of the Word and slide
  editors: write the Mac's signs only, as `⌘Z / Ctrl+Z` would name the key twice. A sheet host with its own `text` calls
  `systemKeys` itself.

### Fixed

- An app type-checks whatever strict options it has. The package brings declaration files (`types/`); before, the app's
  compiler read our sources, which gave errors with `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes` and
  `noPropertyAccessFromIndexSignature`. Plain `tsc` works too.
- Context menus: a screen reader hears which entry is chosen, such as the layout of a slide. Only the check mark said so.
- Word: ⌘Z and ⇧⌘Z behind a Tab, a format or a list level while another writer has the file for longer than a write waits.
  What was taken back was offered again, and Save could write the next letter over the text of the next cell.
- Word: keys pressed right before the editor goes away, behind ⌘Z or a format and an arrow key or Tab, were written where the caret
  stood before. They go where the caret was moved to.
- Word: letters typed behind a Tab in the last cell of a table could be saved into a wrong cell while the new row was not
  added yet. They can only be copied now.
- Word: a document whose first pages came but not the rest says why, and is not left as a part.
- Word: the menu of number styles has an icon of its own; it showed two arrows side by side.
- Sheets: right-click › Format has Underline too, beside Bold and Italic.
- Sheets: in a page without a CSS reset the formula row had a frame 3 px thick. It has a thin line below.
- Slides: the font colour menu no longer offers "Automatic", which did nothing.

## [0.4.0] - 2026-12-27

### Breaking

- The `locale` of the sheet and slide ports is an `OfficeLocale`: a tag as before, or `{ language, numbers }` with the
  signs a person writes numbers and dates with. The reads and writes of a port get it as the host gave
  it. Pass on `numbers` of written and pasted cells too; see the changelog of `amba-office-render`.
- The number fields of `FilterRuleForm` are text fields (`inputmode="decimal"`): a browser's number field reads the
  signs of the browser. A model gets the text as it was typed.

### Added

- `WordPort.locale`, optional: with it the sizes in the Word bar and in its dialogs (page setup, paragraph, table) are shown and read
  with the person's signs, and what is no number is marked. Without it they are as before.
- `PasswordPrompt`: `name` shows the file's name, `autofocus` and `focus()` put the focus into the field, and
  `cancelled` is emitted on Cancel and Esc. `unlock` gets an `AbortSignal` as its second argument, aborted when
  the person cancels, and a slow check says that it is still working. Two texts more:
  `office_password_checking` and `office_password_damaged`; a host with its own `text` gets both keys.

### Fixed

- Word: a format, a list, Tab, ⌘Enter, a pasted table or picture, a note, undo or redo asked for while the file is being written waits for that
  and goes on in the order of the keys; it was refused, and the letters typed right behind it were lost. After half
  a second the page says that something waits. Where someone else changed the text it was for, it is dropped with a notice and the
  letters behind it are kept. A locked file refuses at once, as before.
- Word: a write that found the file busy no longer makes the page read-only for four seconds. It is sent again every half second.
  A host that words `canvas_edit_busy_notice` for a reason of its own does so for `word_agent_waiting` too: that line stands there while keys wait.
- Word: ⌘Z while a format or another action waits takes back that action, not the typed text before it.
- Word: copied table cells keep their tabs, line breaks, paragraphs and blanks; they came out as one line with single blanks. Pasted
  back they are the same, which needs this version of `amba-office-render`.
- Word: a word selected by a double click is copied without the blank behind it, and Cut takes exactly what is copied: the
  blank stays. Selected otherwise, blanks at the ends are copied as before.
- Word: a copy that ends with the end of a paragraph keeps that when it is pasted into a document. The number of a note leaves no
  character in copied text.
- The menu of a cell has no "Edit cell" when the file is locked. It was there, greyed out.
- Word: the [?] of the lock and of a notice is the help button of the other editors, for a mouse, a finger, the keyboard
  and a screen reader. It was a text in brackets.

### Changed

- **A number copied in the sheet and pasted into it is the number of the cell**, also as plain text, from several ranges,
  from "Copy values only", from the cell editor and from the bar of a text that was not saved. `12,345` copied so was
  pasted as 12345 in Vietnamese. Text from elsewhere is read as before.
- `useSheetStats` has `copied(text)`, for `@copied` of `SelectionStatsBar`: **a host calls it**, else a copied average of
  `12,345` is pasted as 12345 in Vietnamese.
- Several ranges that the clipboard refuses can be pasted in the sheet, as one range can.
- A formula may be typed with `;` between its arguments; the cell gets it with `,`.
- A number in a cell is shown for editing and typed with the person's signs: 12.345 opens as `12,345` in Vietnamese
  (before `12.345`). A text that was typed before the signs changed is still written as it was meant.
- The numbers of a chart on a slide are shown and read with the person's signs, not by the language of the page.
- The font size in the bars of sheets and slides has the person's decimal sign (`10,5`); both signs are read as before. So has the
  width or height at a dragged boundary, for a host that gives `useSheetResize` its new option `locale`.
  The line spacings in the menu of a document have it too (`1,5`).
- "My table has headers" is off for a first row of numbers with the person's signs too, such as `1.234.567` in Vietnamese.
- `PasswordPrompt` shows a note without a field when no password can open the file: an encryption that is not
  supported, a file that is damaged or over a limit.

## [0.3.2] - 2026-12-26

### Fixed

- Word: a format bar wider than the editor cut its right end off, and nothing led to what was there: page break, page
  setup, header and footer, page number, table of contents, picture. What has no room is now in the "more" menu, as in
  a sheet, at every width.
- The menu, the colours and the table grid of a control near the right end of a bar open inside the editor.
- Slides: the bar over a text stays inside the window, and has a second row in one that is narrower than the bar.

## [0.3.1] - 2026-12-26

### Fixed

- Word: Enter behind text just typed under a format (⌘B and a word) no longer waits until the text and the format
  are written and laid out, which took a fifth of a second in a long document. The new paragraph is there at once, as
  behind plain text; text, format and split are written behind it in that order, and the pages are laid out once.
  The undo steps are the same. With an engine before 0.10.1 the new paragraph shows when the file has it.
- Word: a font that arrives while typing rests moves the caret with the letters at once, not at the next key.
- A number copied out of a formula in the cell editor or the formula bar and pasted into a cell is the number it is there:
  `1.234` out of `=A1*1.234` was pasted as 1234 in Vietnamese. Needs `amba-office-render` 0.4.1.
- The numbers of a chart on a slide are shown and read as those of cells are: `1,234` is 1234 and was 1.234. In Vietnamese
  12.345 is shown as `12,345`, and `1.234` is 1234. A text that is no number is marked.

## [0.3.0] - 2026-12-26

### Added

- `WordEditor`, in an entry of its own, `amba-office-vue/word`: shows a `.docx`, `.docm` or `.doc` file as
  pages and edits it in place, with typing, formatting, lists, tables, pictures, headers and footers, notes,
  comments and tracked changes. The host gives one object, `WordPort`, with `provideWordPort`; its `host()`
  returns the `WordHost`, the reads and writes of the file. `wordMessages` and `wordText` have the English
  texts, `installWordFonts` takes a loader for fonts, and `dist/word.css` goes with it. Not in it: an engine,
  new files, printing and export. A `.doc` takes fewer edits than a `.docx`; with `saveCopy` the editor offers
  a copy instead. How to use it: [WORD.md](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/WORD.md).
- `SlideEditor`, in an entry of its own, `amba-office-vue/slides`: shows a `.pptx`, `.pptm` or `.ppt` file and
  edits it in place, with text and its format, shapes, tables, charts, pictures, speaker notes and the slides
  themselves. The host gives one object, `SlidePort`, with `provideSlidePort`; its `host()` returns the
  `SlideHost`, the reads and writes of the file. `slideMessages` and `slideText` have the English texts,
  `installDocumentFonts` takes a loader for fonts, and `dist/slides.css` goes with it. Not in it: an engine,
  new files, writing the PDF and a slide show. A `.ppt` takes fewer edits than a `.pptx`: nothing can be
  inserted or duplicated in it. How to use it: [SLIDES.md](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/SLIDES.md).
- `CHANGELOG.md` in both packages.
- `SlideMark` and `BURST_PAUSE_MS` for hosts.
- `SpreadsheetCellInput.plain`, `RawCell.plain`, `RawCell.error`, `previousPlain` of a written cell and
  `EditStep.cells[].beforePlain`, all optional. A host sends `plain` and `error` on to the session as they
  came, else a formula it undoes to is read as typed and an error as a text.
- Finding a text in a document's text: `findAllText` for a find box, with `matchCase` and `wholeWord`, and
  `findQuote` for a quoted text whose spaces, accents or capitals may differ. Both answer with places in the
  text as it was given.
- `WordPort.unsent`, optional: the host keeps the text of comments and replies that are typed and
  not sent (`WordUnsent`, `WordCommentBox`), so that it can ask before a window closes. A new comment is
  kept by its paragraph. `WordUnsent.sent`, `landed` and `author`, optional: a text whose write was
  never answered goes from its box once the file has it for certain, signed by the user.
- `CellActions.waiting`, `onWaiting` and `restore` (`CellWaiting`), and the same in
  `useSheetCellActions`: the text that is typed in the boxes of cells and not saved, for a host that
  keeps it when the view closes. Each entry says what it was typed for: the cell, the file's version
  (`fileVersion`) and what stood there. Text for which one of them is another one now goes to `onLost`,
  to be copied, and into no box; a note that is in the sheet exactly once is followed to its new cell.
- A notice for notes and links that cannot be read (`canvas_notes_unread`): nothing is saved
  over a note that the box did not show.
- A sheet name whose sheet is gone or changed says so beside its box (`sheet_rename_lost`).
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
- Opening a sheet and scrolling do not wait for the marks that need other sheets.
  After `ViewWorkbook::marks_later` a sheet is given out without them; `marks_open` says that some may be
  missing, and `finish_marks` makes them, on a thread of the host. A session does this by itself: it
  sends `SessionEvent::SheetReady` once more, for a sheet that was whole already, when cells have other
  marks than before. `useSheetGrid` then loads the cells again and keeps the selection, the place and the
  text that is being typed. The crate and `amba-office-vue` belong together here: an older page ignores
  the second event and shows these marks only when it reads the sheet the next time.
- The active cell's name for screen readers says when its value was computed, could not be, or
  may be out of date.
- List validation, spills and computed values for the sheet editor, in `amba-office-vue/sheet`:
  `useSheetValidation` with `SheetValidationList`, `useSheetSpill` with `SheetSpillOutline`,
  `useSheetComputedNote` with `ComputedValueChip`. A host answers `readValidationList`,
  `listAccepts` and `readSpills` of `SheetEditTransport`, all optional.
- The format bar, freeze panes, column and row sizes, and the stats of a selection for the sheet
  editor, in `amba-office-vue/sheet`: `useSheetFormat` (with `sheetFormatControls`),
  `useSheetFreeze` (with `useSheetFrozenView`), `useSheetResize` and `useSheetStats`. A host answers
  `readCellFormat`, `previewNumberFormat`, `format`, `freeze`, `resize`, `resizeDefault` and
  `readSelectionStats` of `SheetEditTransport`, all optional: a tool without its calls is not shown.
  `SheetTextKey` and `sheetMessages` have their texts, so a full translation needs the new keys.
- Sort, filter, replace, table design and the number check for the sheet editor, in
  `amba-office-vue/sheet`: `useSheetSort`, `useSheetFilter` (with `sheetFilterRules`),
  `useSheetSortFilter`, `useSheetReplace`, `useSheetTableDesign` (with `sheetTableItems`) and
  `useSheetNumberCheck` with `SheetNumberCheckBar`. A host answers `planSort`, `sort`,
  `readFilters`, `readFilterValues`, `filter`, `replaceFind`, `replace`, `numberCheck` and
  `acceptRecalculated` of `SheetEditTransport`, all optional: a tool without its calls is not
  shown. `SheetQuestions` lets a host ask with its own dialogs. `SheetTextKey` and `sheetMessages`
  have the texts, so a full translation needs the new keys.
- Drawings, charts, links, notes and pivot tables for the sheet editor, in
  `amba-office-vue/sheet`: `useSheetDrawings` (with `useSheetChartTools`, `useSheetDrawingLinkEdit`
  and `SheetDrawingLinkDialog`), `useSheetLinks`, `useSheetCellActions`, `useSheetPivot`,
  `useSheetPivotCreate` and `useSheetPivotFields`. A host answers `moveDrawing`, `deleteDrawing`,
  `setDrawingLink`, `editChart`, `readNotes`, `editNote`, `clearContents`, `listPivots`,
  `refreshPivot`, `createPivot`, `pivotPanel` and `editPivot` of `SheetEditTransport`, all optional: a
  tool without its calls is not shown. Web addresses are handed to the host, never opened.
  `SheetTextKey` and `sheetMessages` have the texts, so a full translation needs the new keys.
- Cleaning the file and the PDF dialog for the sheet editor, in `amba-office-vue/sheet`:
  `useSheetTidy` with `SheetTidyDialog` and `SheetTidyProgress`, `useSheetPdfExport` with
  `SheetPdfDialog`. A host answers `tidyInfo`, `tidy`, `printLayout`, `printPage`, `exportPdf` and
  `savePageSetup` of `SheetEditTransport`, all optional: a tool without its calls is not shown.
  `SheetTextKey` and `sheetMessages` have the texts, so a full translation needs the new keys.
  `installDocumentFonts` is in this entry too, for the preview's fonts.
- `PasswordPrompt`, which asks for the password of a protected file and hands it to the host alone.
  Its texts are the `office_password_*` messages. New theme variable `--ao-dialog-shade`.
- The loading icon of `PasswordPrompt` turns while the file is being opened; it stood still.
- `createPivotFields` takes `fileMark`, and `useSheetPivotFields` gives it: a change
  of the field panel that waited (its pause, or held changes) while someone else changed the file is
  refused with `canvas_edit_conflict` and the panel is read again. Changes that were held stay in the
  panel, as far as their fields still exist, for the next update (`keepFields`).
- A change of the pivot field panel made while another tool's write was being saved
  was refused as a conflict, which also ended the undo steps. It waits for that write now (option
  `saving` of `createPivotFields`), and an undo pressed meanwhile waits for the change. A change
  refused because the file is read-only for now says so.
- ⌘-click (Ctrl-click) where a linked picture or shape lies over a cell with a link opens the
  object's link, not the cell's under it. Over a cell without a link it selects the object, as before.
- A sort that changes nothing in the file says so (`canvas_sort_in_order`) and adds no
  undo step. A host answers such a sort with the file version it was sent. `SortNoticeKey`,
  `SheetTextKey` and `sheetMessages` have the new key, so a full translation needs it.
- `PromptQuestion.placeholder`, a hint in the empty text box of `askPrompt`.
- `ConfirmDialog` and `askConfirm`, a question with one, two or three answers.
- `PromptDialog` and `askPrompt`, a question answered with a text and, if wanted, a check box.
  `ConfirmQuestion.destructive` starts the dialog of `askConfirm` on Cancel.
  `ConfirmQuestion.start` names the answer it starts on: the question of a warning rule starts on No,
  so Enter pressed twice after a value the rule warns about does not write it. Enter held down
  answers no `ConfirmDialog`.
- The canvas grid's controller, in an entry of its own, `amba-office-vue/sheet`:
  `useSheetGrid` (layout, tiles, scroll, zoom, paint loop), `useSheetZoom`, `useSheetWheel` and
  `delayedFlag`, behind the host ports `SheetGridPort` and `SheetZoomStore`. It needs
  `amba-office-render`, now a peer dependency; the main entry does not import it. The parts it is
  built on are new render-ts exports: `createTileClient`, `BudgetLru`, `estimateTileBytes`,
  `prefetchPlan`, `TileMotion`, `warmOrder`, `ScrollAccumulator`, `normalizeWheel`,
  `innerScrollTakes`, the zoom maths (`anchoredScroll`, `clientToView`, `viewToClient`,
  `wheelZoom`, `stepPct`, `clampPct`, `ZOOM_PRESETS`) and the `GridPerfSink` types.
- The parts of a spreadsheet editor in `amba-office-vue/sheet`: `useSheetSelection`,
  `useSheetPointer`, `useSheetKeys`, `useSheetEditor`, `useSheetEditorView`,
  `useSheetFormulaPoint`, `useSheetFormulaHints`, `useSheetFormulaState`, `useSheetPaste`,
  `useSheetFillHandle`, `useSheetFind` (with `hostFindPages`), `useSheetTabs` (with
  `sheetTabsPort`), `useSheetHostPorts`, `useSheetOverlayBoxes`, `useSheetNotice` and
  `useSheetEditGuard`. The host supplies the writes (`SheetEditTransport`), the file's facts
  (`SheetFileInfo`), the search (`SheetSearchPort`), the grid's own copy (`SheetOwnCopyPort`) and
  the texts (`SheetTextKey`).
- The assembled spreadsheet editor in `amba-office-vue/sheet`: `SheetEditor`, drawn from
  `useSheetShell` over one host port, `SheetShellPort`. A host plugs its own tools in with
  `attach(tools)` (`SheetTools`) and draws them in slots; without any, the grid opens, selects,
  edits, undoes, finds and changes sheets.
- English texts for every `SheetTextKey` in `amba-office-vue/sheet`: `sheetMessages`, and
  `sheetText(key, params, messages)`, which fills the placeholders and falls back to them.
- Context menus. `ContextMenuList` draws one level with its flyout submenus, `ContextMenu` a
  whole menu at a point of the window, and `groupCellMenu` sorts a sheet's cell entries into
  submenus (`cellMenuLabels` in `amba-office-vue/sheet` names them).
- `useSheetStructure` in `amba-office-vue/sheet`: insert and delete rows, columns and cells,
  with the menu entries, the keys, the notices and the port of `StructureDialog`.
- Texts for clearing cells, and `clearContents` in `SheetEditTransport`, for a host that adds
  `createCellActions` to its editor.
- For a host whose grid goes away with texts typed in it (`createCellEditor`,
  `useSheetEditor`): `leave(on)` keeps every text that is not written out of its cell and writes
  nothing over a change another writer made since the cell was opened, `owed()` lists the texts the
  file does not have, `forget()` gives them up. `createEditHistory` has `outsideChanges()` and the
  option `closed`.
- `Icon` knows the icons that the menus of the sheet and of its tabs name.
- A write that lands on another sheet than the one shown, and its undo and redo, say
  so at the end of their notice ("Undone · on sheet Jan"), or alone when there is none. The view
  stays where it is. New: `canvas_on_sheet` in `SheetTextKey`, `noteSheet` and `noticeSheet` of
  `useSheetNotice`, `onWritten` of `createEditHistory`, and `EditStep.wide` for a step that is about
  the whole workbook.

### Changed

- **Breaking: `amba-office-render` is a peer dependency.** A host that has only the small controls
  installs it too: before `npm install amba-office-vue`, after `npm install amba-office-vue amba-office-render`.

### Fixed

- Half an emoji in a comment, a reply or the notes of a slide was sent to the host of `WordEditor` and
  `SlideEditor` as it was, and a host that parses its calls as strict JSON refused the whole call. The half is
  left out now in every call to `WordHost` and `SlideHost`; whole texts and bytes are sent as they are.
- The box of a cell's note showed the text typed for one cell on the cell it was opened on
  next, and Save wrote it there; opened after the link box it was empty, and Save deleted the note.
  Save, Reply and Resolve dropped what was typed in the box's other field.
- Half an emoji (a lone surrogate, as a paste of cut-off text may bring it) in a typed or pasted
  cell, a sheet name or the find box of `useSheetShell` was sent to the host as it was. A host that
  parses its calls as strict JSON refuses the whole call for it, so nothing of the write was saved. The
  half is left out now, in the check of a cell with a list too; whole emoji and all other characters
  are sent as they are.
- A new sheet name was gone when the file did not take it, as after a change by someone else. The
  rename box closes only after a yes now: refused, the name stays and Enter sends it again, Esc gives
  it up, and nothing is sent by itself. When someone else changed the file, or the sheet is gone, the
  name belongs to no tab any more: the tab of that name may be another sheet. It can be copied, and a
  double-click on a tab gives it to that sheet. `SheetTabsPort.rename` answers `false` for a refusal;
  `holdName`, `fileKey` and `sheetsMark` (another value after someone else's change) are new and optional,
  and `heldName` of `useSheetTabs` has the name for a host that closes the file.
- A copy or cut of cells that the clipboard refused, or never answered, said nothing, and a paste
  then wrote what the clipboard held before. The sheet pastes its own copy now, and a cut moves its
  cells, until something newer is on the clipboard; that other programs did not get the copy is said.
  When the window was left while the cells were still being read, a cut is a copy only, and a paste
  pressed before they are read writes nothing; both are said.
  More than 100,000 cells are not copied, and that is said with the limit.
- A second copy or cut, or a change of sheet, while the cells of the first one were still being
  read could mark the wrong cells or copy those of the other sheet. The last one pressed counts, and
  a paste waits for it.
- `useSheetHostPorts` takes `cut: { can, begin, end }` in place of `{ can, mark }`: the cells are
  marked as cut once the sheet has its own copy of them, before the clipboard answers. A host's texts
  need five more keys, `canvas_copy_too_big`, `canvas_copy_here_only`, `canvas_cut_copied_only`,
  `canvas_paste_copy_unfinished` and `office_kept_copy_failed`.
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
- The grid could show the cells of a newer file in the rows of an older layout, when the file
  changed between the two reads. `SheetSource.tile` gets the layout's `fileVersion` as a fourth, optional
  argument. When the file is another version by then, the host answers its cells marked
  (`xlsx::tile_codec::mark_other_version`, `FLAG_OTHER_VERSION`; `TILE_FLAG_OTHER_VERSION` in the
  renderer): the grid shows them, reads the layout again without a notice, and places no typed text
  by them (`grounded`). A host that ignores the argument works as before.
- A grid that closed while its sheet was read went on asking the host for the cells.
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
- An undo pressed while a paste was reading the clipboard, or while a new column width
  waited for another write, took the step before them. It waits for them now, and does nothing when
  the paste wrote nothing. New: `EditHistory.hold`, and the optional `hold` of `EditWriter`.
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
- A refusal because a write is under way was silent while a warning showed. It takes the place of
  a warning now, not of an error (`showNotice` has a fourth argument for it). The format painter's
  and the drawings' refusals are shown as warnings: their `notify` has the argument `warn`.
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
- The notice that a write is under way (`canvas_edit_busy_notice`) is shown once while actions are
  refused one after the other, and does not cover a warning or an error that is being read.
  `useSheetNotice` takes that text as `busy`.
- The format painter let go of the mouse outside the grid wrote formats on the cells still
  selected, and stayed armed on another sheet with the first sheet's range. Only a press on the grid
  paints, and another sheet or file lets it go.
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
- A text committed just before the sheet editor closes still grows the Excel table beside it,
  and texts behind a conflict no longer wait for a reload that never comes.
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
- A value committed just before the grid closes, and still being checked or waiting for the
  write before it, was dropped. It is now written, and a value the rule refuses still shows its
  alert.
- Keys pressed while a cell was being saved were dropped. The next cell now opens
  at once and is written after the one before it, with its own undo step (Delete too). During a
  write that can move cells the editor stays closed and says so (`canvas_edit_busy_notice`). A
  text that waited and could not be written goes back into its cell. After a conflict no waiting
  text is written: another program may have moved its cell, so all of them come back one by one.
  New: `queueCommit`, `stopped`, `conflicts`, `layoutBehind`, `replaying`, `EditHistoryState.commits` and
  `EditHistoryState.waiting` (typed cells wait: refuse other edits) in `createEditHistory`; `file`,
  `select` and `notify` in `CellEditorOptions`; `reopenKept`, `dropKept` and
  `CellEditorState.kept` in `createCellEditor`.
