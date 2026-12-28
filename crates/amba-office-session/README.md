# amba-office-session

The part between the [`amba-office`](https://github.com/ltdangkhoa/amba-office) engine and an
app that lets people, and possibly agents, edit Office files on disk.

`amba-office` turns bytes into other bytes. This crate looks after the file:

```rust,no_run
use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::text::FontLibrary;
use amba_office_session::{
    Actor, CellBatch, CellEdit, Limits, NoRevisions, Ports, Session, SessionError, Target,
    WriteMeta,
};

fn main() -> Result<(), SessionError> {
    // One session for the whole app. This one keeps no old versions, so nothing can be undone; an
    // app that wants undo implements `RevisionStore`.
    let ports = Ports::new(FontLibrary::bundled()).with_revisions(Arc::new(NoRevisions));
    let session = Session::new(ports, Limits::default());

    let budget = Target::without_revisions("/home/kim/Budget.xlsx");
    let opened = session.open(&budget)?;

    // Someone types a formula into C2.
    let typed = [CellEdit::new(1, 2, "=B2*1.1")];
    let batch = CellBatch::new(&opened.sheet_names[0], &typed, Locale::EnUs);
    let person = WriteMeta::new(&Actor::Owner, "grid");
    match session.edit_cells(&budget, batch, &opened.version, &person) {
        Ok(done) => println!("saved; the next change is made on {:?}", done.write.version),
        // Another program changed the file since it was opened: show it again, then ask.
        Err(SessionError::Conflict { .. }) => println!("the file changed, nothing was written"),
        Err(e) => return Err(e),
    }
    session.close(&budget);
    Ok(())
}
```

- **Views.** A session opens spreadsheets, gives a grid their geometry, cells, charts and find
  results, keeps a few files in memory and reads a file again when it changes on disk. The first
  rows of a large sheet come at once, the rest follows with an event. Text documents are laid out
  as pages; after an edit a viewer gets only the pages that changed, and an editor the lines
  of a page with every caret place and where the arrow keys go from each line. The lines of a
  paragraph somebody types in come before the text is written. Slide decks are drawn once
  for all their slides, thumbnails and the PDF.
- **Editing.** The same session writes cells typed into a grid, operations, whole files, copies
  and undo. A write waits for the file, checks that it is the expected one, records the old
  bytes and only then replaces it. After an error the file is unchanged.
- **Text documents.** An edit of a `.docx` or `.doc` is checked and written the same way. What a
  person types in one go is one step to undo, however often it was saved meanwhile. The edits of
  a page view are here: text typed, split, joined, pasted and formatted, lists, headers and
  footers, the page, a table of contents, pictures, tables, notes, comments, tracked changes, and
  find and replace.
- **Slides.** An edit of a `.pptx` or `.ppt` is checked and written the same way: slides added,
  copied, deleted and moved, text typed and formatted, pictures, tables, charts and shapes. An
  edit that changes nothing is no step to undo.
- **Planning.** A paste, a cut and paste, the fill handle, rows, columns and cells that come and
  go, changes of the sheet tabs, the actions of a format bar, column and row sizes, sorting,
  filters, tables, pivot tables, charts, notes and links, worked out as operations for the
  session to write. A session plans and writes in one go, so that nothing changes between the two.
- **Pictures and shapes.** Moving, resizing, deleting and linking one, in `.xlsx` and, but for
  the links, in `.xls`.
- **Sorting and filters.** Which block a sort takes, what a column's checklist lists, and which
  rows a filter hides. The caller passes the language and today's date.
- **Find and replace.** The cells a search matches, and the operations that write the new text
  into one cell or into all of them.
- **Checking numbers.** The formulas whose saved value differs from a recalculation, and a write
  that takes the new values over.
- **Very large sheets.** A filter is written into a sheet of any size, without parsing it.
- **Cleaning.** Empty formatted cells and unused named styles, which can make a small table a
  heavy file, are removed; every sheet is compared before the file is written.
- **Figures.** The sum, average and count of a selection, however large, as a status bar shows
  them.
- **Printing.** A PDF of the chosen sheets, the pages of a print preview, and the choices of a
  print dialog saved as the file's page setup.
- **Huge files.** Limits on the pages, the slides, the unpacked text and the time of a read, for an app that
  sets them. The reads of a file that nobody shows any more can be ended.
- **One lock per file.** Two writers in one process take turns, whatever path they used to
  reach the file.
- **Atomic writes.** A reader sees the old file or the new one, never half of one.
- **Today's values.** With `Ports::with_clock` a workbook shows what `TODAY()`, `NOW()` and all that
  depends on them are now. Opening a file never changes it; a write saves the values of its moment.
- **Ports.** Traits the app implements to keep revisions, say who is working on a file, tell the
  time, and hear about changes.
- **Older and protected files.** `.xls`, `.xlsb` and `.ods` as workbooks or saved as an `.xlsx`
  copy, `.doc` and `.ppt` saved as a `.docx` or `.pptx` copy, CSV and TSV files,
  read in the encoding and with the delimiter found or chosen and edited field by field, and password-protected files of every type, unlocked for as long as the app runs and saved with the
  password they have. A copy never replaces a file.

## Features

All are on by default. Without one of the last three the functions stay, and what needs it is refused with the code
`pdf_not_in_build`, `legacy_not_in_build` or `encryption_not_in_build`.

| Feature | Holds |
|---|---|
| `bundled-fonts`, `fallback-fonts` | the fonts of `amba-office`, about 9 MB |
| `pdf` | the PDF of a workbook or a deck |
| `legacy` | `.xls`, `.xlsb`, `.doc` and `.ppt`, also with a password |
| `encryption` | `.xlsx`, `.docx`, `.pptx` and `.xlsb` with a password |

It has no UI and no async runtime. Call it from a thread that may block.

**Status:** the API is young. Before 1.0 a minor version may change it.

Licensed under either of Apache License 2.0 or MIT, at your option.
