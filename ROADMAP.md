# Roadmap

What comes next, in the order we plan to do it. It says what we intend, not what we promise: before
1.0 the order can change, and there are no dates. What works today is in
[docs/FEATURES.md](docs/FEATURES.md), what has changed in [CHANGELOG.md](CHANGELOG.md).

**Repairs come first.** A wrong number, lost text, a file another program cannot open or a security
problem is repaired before any item below, in a patch release that changes no API.

```mermaid
flowchart LR
    A["0.10.x<br/>repairs"] --> B["0.11<br/>protected files,<br/>right numbers"] --> C["0.12<br/>easy to embed"] --> D["0.13<br/>everyday<br/>spreadsheets"] --> E["0.14<br/>documents<br/>and slides"] --> F["0.15<br/>very large files,<br/>OpenDocument"] --> G["1.0<br/>stable API"]
```

| Release | Theme | What it brings |
|---|---|---|
| **0.10.x** | Repairs | <ul><li>Enter right behind a word just set in bold as fast as anywhere else in a long document</li><li>small losses of text and formatting that we know of</li><li>the scenarios that drive the editors in the sample app, for contributors to run</li></ul> |
| **0.11** | Protected files, right numbers | <ul><li>password-protected `.xlsx`, `.docx` and `.pptx`: open them, then edit and save them with the same password</li><li>more calculated functions: `IFS`, `CHOOSE`, `SUBSTITUTE`, `SEARCH`, `FIND`, `ROW`, `LOOKUP`, `LARGE`, `PMT` and others, then `TODAY` and `NOW`</li><li>numbers typed with the decimal and grouping signs of the user's region</li></ul> |
| **0.12** | Easy to embed | <ul><li>a Tauri 2 plugin and one component: a path in, an editor out</li><li>a way to use it in a page that is not written with Vue</li><li>a small sample app, and measured figures for size and memory</li></ul> |
| **0.13** | Everyday spreadsheets | <ul><li>the rest of AutoFilter</li><li>editing conditional formats, all kinds of data validation, defined names</li><li>inserting charts</li><li>hiding and showing rows and columns, sorting by several columns, new files</li><li>a mark on numbers stored as text</li></ul> |
| **0.14** | Documents and slides | <ul><li>documents: equations on the page, changes recorded as you type, links, line breaks closer to Word's, PDF from the editor</li><li>slides: pictures, fills and lines, aligning and grouping, replace, new decks, a full-screen show</li></ul> |
| **0.15** | Very large files, OpenDocument | <ul><li>faster pasting, formatting and opening in very large workbooks</li><li>`.odt` and `.odp`: view, and edit by converting to `.docx` and `.pptx`</li></ul> |
| **1.0** | Stable API | <ul><li>only a major release breaks the API from here on</li><li>before it: use in several independent apps, complete guides, longer fuzzing</li></ul> |

## Formats

| Formats | Aim |
|---|---|
| `.xlsx` · `.docx` · `.pptx` | Edited in depth. This is where the work goes. |
| `.xls` · `.doc` · `.ppt` · `.xlsb` · `.ods` | Shown right, with the editing there is today. What they cannot carry is refused with a reason, and saving as a modern format is offered. |
| `.csv` · `.tsv` | Edited in place, in their own encoding. |
| `.odt` · `.odp` | 0.15, see above. |

## Not planned

- Running macros. They are copied unchanged and never executed.
- A service or an account. The packages work on the file in front of them and make no network call.

## Say what you need

Open a [feature request](https://github.com/ltdangkhoa/amba-office/issues/new/choose) and say what
you want to do with which kind of file. A report from an app that embeds the packages carries weight
here. For a bug, a small file you made yourself helps most; never attach a real document.
