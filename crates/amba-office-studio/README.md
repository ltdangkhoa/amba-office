# Office Studio

A small desktop app that opens and edits spreadsheets, Word documents and slide decks with the
`amba-office` crates and npm packages. It shows how a host puts them together, and it is where they are tried out by hand. It has no
account and makes no network call; a web or mail link of a file opens in the system's own app.

It opens `.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`, `.csv` and `.tsv` files, and edits all but `.ods`.
A `.csv` or `.tsv` file holds values, rows and columns; the button at the right end of the footer shows its delimiter and encoding, and changes them.
It opens and edits `.docx`, `.doc`, `.pptx` and `.ppt` files.

Spreadsheets:

| Works | Not in this version yet |
|---|---|
| Type values and formulas; fill by dragging the handle or with a double-click on it | |
| Drag the edge of a row or column header, also to hide it; a double-click fits the content | |
| Fonts, colours, borders, alignment, cell styles, number formats with codes of your own, merged cells, the format painter: with the bar, the cell menu or the keys; conditional formats | |
| Copy, cut and paste with formats and merged cells, up to 200,000 cells at once; clear cells | |
| Notes: write, change, answer, resolve and delete them; web links, mail links and links to a place in the file: set, follow with ⌘-click / Ctrl-click, change and remove them | Notes and links of cells in `.xls` files |
| Pivot tables in `.xlsx` and `.xlsm` files: make one from the cells around the active one, move its fields, group dates and numbers, refresh one or all of the sheet | Pivot tables with calculated fields and some other features, which are only shown: the menu says why |
| Pictures, shapes and charts: move, resize and delete them, and set, change, follow or remove their link; a new chart of the selected cells; a chart's title, type, data, legend and axis titles in `.xlsx` and `.xlsm` files | Pictures, shapes and charts in `.xlsb` files, which are only shown |
| Undo with ⌘Z / Ctrl+Z, redo with ⌘⇧Z / Ctrl+Y | Undo, Redo and Copy in the Mac's Edit menu for cells: the menu offers them only for the text of an open cell |
| Data validation: set and cleared, typed values checked, the list of a cell to pick from | |
| Names for cells, numbers and formulas: made in the name box or the list of names, used in formulas, changed with the formulas that use them, and gone to | Names that the file hides |
| See which cells a formula spilled into, and which values the app computed because the file has none | |
| Find and replace, in one sheet or the whole workbook (replace in `.xlsx` and `.xlsm` files); zoom, sum and count of a selection | |
| Tables in `.xlsx` and `.xlsm` files: make one, let it grow as you type, add and delete its rows and columns, its options, resize it, turn it into plain cells | |
| Check the saved results of the formulas against a fresh calculation, and save the right ones, in `.xlsx` and `.xlsm` files | |
| Sort by a column and filter by values, numbers or dates, in `.xlsx` and `.xlsm` files | |
| Freeze rows and columns, in a file that is only shown until it is closed | |
| Insert and delete rows, columns and cells, with the cell menu or the keys | A warning before a delete that leaves `#REF!` in formulas |
| Several files as tabs; add, rename, move, copy, hide, colour and delete sheets | |
| Export `.xlsx` and `.xlsm` files as PDF, with a preview and page settings that can be saved in the file | Printing |
| Clean a bloated `.xlsx` or `.xlsm` file: empty formatted cells and unused styles go, as one step to undo | |
| Open a file that has a password, in all three editors (`.xls`, `.xlsx`, `.xlsm`, `.xlsb`, `.docx`, `.pptx`); a save keeps it, and a lock on the tab says so | Set, change or remove a password; files that open with a certificate |
| Make a new, empty file; save a copy of the same type; save an `.xls`, `.xlsb` or `.ods` file as `.xlsx` | Other types to save as |

Word documents:

| Works | Not in this version yet |
|---|---|
| Type on the pages, also in headers, footers, notes and text boxes; undo and redo | `.docm` files |
| Fonts, colours, alignment, spacing, indents, lists | |
| Find and replace; zoom; a sidebar with the pages | Export as PDF, printing |
| Tables: insert, change, resize and delete them, and paste cells | |
| Pictures: insert from a file, paste, resize and remove them | |
| Page size and margins, page breaks, page numbers, headers and footers, footnotes and endnotes, a table of contents | |
| Accept and reject tracked changes; write, answer, resolve and delete comments | Record changes as you type |
| Make a new, empty document; save a copy; edit a `.doc` as it is, or save it as `.docx` | |

Slide decks:

| Works | Not in this version yet |
|---|---|
| Type on the slides, also in table cells and empty placeholders; undo and redo | `.pptm` files, a new deck |
| Fonts, sizes, colours, alignment, bullets, levels | |
| Add, duplicate, delete and move slides; change their layout | Show animations and transitions |
| Move, resize, turn, copy, arrange and delete shapes; add a text box | Fills and lines of shapes |
| Insert tables and charts, change their rows, columns and numbers; insert or replace a picture | |
| Speaker notes | |
| Find in every slide; zoom; a sidebar with the slides | Export as PDF, printing, a full-screen show |
| Make a new, empty deck; save a copy | |

## Start

From the root of the repository, with Node.js and Rust installed:

```bash
node crates/amba-office-studio/scripts/start.mjs
node crates/amba-office-studio/scripts/start.mjs ~/Desktop/Budget.xlsx
```

The first start may download npm packages and builds the app, which takes several minutes. Close
the window or press Ctrl-C to stop. The page is served on port 1450.

## Your files

- Enter, or leaving the cell, saves the change to the file. A text that could not be saved stays
  open in its cell; Esc drops it. Closing a tab or the window saves the open cell first, and stops
  when that fails, or when a note or link is typed and not saved.
- Text typed in a document or deck is saved at a short pause. Text that could not be saved stays on the page
  with the reason, to save, copy or discard. Closing saves what was typed last, and stops while a
  text is not saved or a comment is not sent.
- A note or comment is signed with the name in the field at the top of the window, "Studio user" while that is
  empty. The name stays on this computer, and the app never takes it from the system.
- Numbers and dates have the signs of this computer's region, whatever language the window has: `1.234,5` or
  `1,234.5`. The app asks the system for them when it starts; if it says none, those of US English count.
- Undo ends when the file is closed or another program changes it.
- Before a change is written, a full copy of the file goes to the `revisions` folder in the app's
  data folder (on a Mac: `~/Library/Application Support/io.github.ltdangkhoa.amba-office-studio`).
  Undo reads it, and then drops it, as the file holds the same again. If the copy cannot be kept, nothing is written.
- Kept are at most 200 copies and 500 MB per file and 2 GB in all. The oldest go first; the
  newest copy of an open file always stays. You can delete the folder while the app is closed.
- "Save a copy" and "save as `.xlsx`" never replace a file, also when the system's dialog offered to.
  An exported PDF replaces the file you chose in that dialog, and no other; when it cannot be
  written, the old one stays as it was.
- The `.xlsx` copy leaves macros out and has no password. The app says so, and asks first about the
  password.
- A password is written nowhere. What opens the file with it is kept in memory until the file is
  closed.
- When another program changes an open file, the studio reads it again. A change made at the very
  moment the studio saves can still be lost: no lock keeps other programs out.

## How it is built

| Folder | Holds |
|---|---|
| `src-tauri/src` | the window and how it closes, the menu, the files of the command line; the files themselves, their reads, writes and undo copies are in [`amba-office-tauri`](../amba-office-tauri/README.md) |
| `src` | the page: the window's bar, the file tabs, and an `OfficeEditor` of [`amba-office-vue/tauri`](../../vue/docs/TAURI.md) for each file |
| `src/host` | the open files, the author, the theme, and what the tests in the running app look into |
| `specs` | the tests of the page with a deck and a workbook: they use a test kit from the source of `amba-office-vue`, which the package does not deliver |
| `scripts` | packing, starting, and the checks that nothing is imported from outside and that a release has nothing of the tests |
| `qa` | the tests in the running app: the runner, the page's side and the scenarios |

The plugin also has the command for a new deck. The page does not offer it yet.

`amba-office-render` and `amba-office-vue` are not in `package.json`: the studio runs on the
sources in this repository, not on the last published versions. `scripts/pack.mjs` builds them, runs
`npm pack` and unpacks the result into `node_modules`, so the studio gets exactly the files a user of the
packages gets.

Checks, in this folder and after `node scripts/pack.mjs`: `npm run typecheck`, `npm test`,
`npm run build`, `npm run check:imports`, `npm run check:release`.

### Tests in the running app

A scenario opens the real studio on files it makes itself, types and clicks in it, and compares the
files on the disk. When you change an editor or the studio, run the scenarios that touch what you
changed. One command, from this folder:

```bash
node qa/run.mjs --scenario dialogs
```

- **It needs** a Mac or a Windows PC with somebody logged in, and what starting the studio needs: Node 24 and
  Rust. It installs the page's packages and builds a debug app by itself; the first time takes some
  minutes. Linux is not supported, and CI does not run the scenarios, because they need a system
  with a window server.
- **You see no window.** The app stays hidden, takes no focus and uses neither your keyboard nor your
  clipboard. Its home folder is a scratch folder, which is removed at the end. Screenshots are taken
  on the Mac only.
- **The report** is in `qa-report/<scenario>/<time>/`: `report.json`, a screenshot for each step and
  `app.log`. The command ends with 0 when no step failed. Git ignores the folder.
- **The scenarios** are listed in `qa/scenarios.ts`, by name: `x-` for sheets, `w` for documents, `p`
  and `slide` for decks, and the studio's own at the end. Start with `dialogs`, `everyday-edits`,
  `word-everyday`, `deck-everyday`, `locked` (files with a password) and `viewer` (files without our bars). Run one at a time.
- `--no-build` uses the app that is already built, `--steps id,id` runs only some steps, and `--port`
  changes the port of the page server (1451). The other options are in the
  [README of `amba-office-qa`](../amba-office-qa/README.md), the crate with the harness, the fixtures
  and the scenarios that any app with these editors can run.

`qa/differences.ts` names the steps the studio skips, each with the reason; the report shows them as
skipped. `LEFT_OUT` there names the scenarios of `amba-office-qa` that the studio does not run, and why:
a new one is registered or gets its reason, or `npm test` fails. Some steps read a saved file with a second program too, one that converts workbooks and is
called as `program from to`. They are skipped unless you give its path:
`--env STUDIO_QA_CONVERTER=/path/to/it`.

`grid-open-perf` and `grid-scroll-perf` measure speed, and their limits were measured on one
Mac: on another machine add `--env QA_BUDGETS=report`, which notes the limits only. `x-edit-sweep` takes up to
two and a half hours.

The fonts come from the `amba-office` crate and are listed with their licences under "About".

Licensed under either of Apache License 2.0 or MIT, at your option.
