# Changelog

All notable changes to `amba-office-tauri` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this crate
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, a minor version
may break the API. The commands of the page are not part of it: they belong to `amba-office-vue` of the
same release.

## [Unreleased]

It goes with the next `amba-office-vue`: update both together.

### Added

- `.doc` and `.ppt` files are opened and edited, and saved in their own type. What such a file cannot hold is refused, and
  the page can save a `.docx` or `.pptx` copy.
- The command `new_file` asks where, makes an empty `.xlsx`, `.docx` or `.pptx` file there and opens it. Its permission is
  `allow-new-file`.
- The command `pick_picture`: the system's dialog for a PNG, JPEG or GIF picture of up to 20 MB. The page gets its bytes, not
  its path. An app that lists the permissions of the plugin one by one adds `allow-pick-picture`.
- The command `word_export_pdf` saves a document as a PDF, with the feature `pdf`. Its permission is `allow-word-export-pdf`.
- The command `calculate` calculates every formula of a workbook that is set to manual calculation. Its permission is
  `allow-calculate`.
- The command `hide_lines` hides rows or columns, or shows them again. Its permission is `allow-hide-lines`.
- The command `number_text` turns numbers that are stored as text into numbers, or has them marked no more. Its permission is
  `allow-number-text`.
- The command `sort_colors` lists the colours that a column can be sorted by. Its permission is `allow-sort-colors`.
- The commands `cond_formats` and `edit_cond_formats` read and change the conditional formats of a sheet. Their permissions are
  `allow-cond-formats` and `allow-edit-cond-formats`.
- The commands `cell_rule`, `cell_allows` and `set_validation` read the data validation of a cell, check what is typed against it, and
  set or clear it. Their permissions are `allow-cell-rule`, `allow-cell-allows` and `allow-set-validation`.
- The commands `names` and `edit_name` read the defined names of a workbook, and add, change or delete one. Their permissions are
  `allow-names` and `allow-edit-name`.
- The command `sort` also takes further columns, `then`, for the rows that are equal in the first.
- The command `copy_as_ods` saves a `.csv` or `.tsv` file as a new `.ods` file. Its permission is `allow-copy-as-ods`.
- The command `add_chart` draws a new chart of cells. Its permission is `allow-add-chart`.

### Changed

- Pages, slides, charts and PDFs also use the fonts of the machine. A PDF has Japanese, Chinese, Korean and Thai text where it
  had empty boxes, and a document that asks for a family only the machine has is laid out in it.

## [0.2.0] - 2026-12-28

It goes with `amba-office-vue` 0.6. What a host changes is in [Moving to 0.13](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#moving-to-013).

### Added

- `.csv` and `.tsv` files are edited: cells, pasting, clearing, rows and columns, replace, undo. The page can read one with
  another delimiter or in another encoding, save it in another encoding, and copy it as `.xlsx`.
- `Builder::legacy_text` names the encoding of delimited files that are not UTF-8. Without it that depends on the language of
  the page; it was Windows-1258 for everyone.

### Changed

- Reading a delimited file ends when its last window is closed, and at `read_time`.

## [0.1.0] - 2026-12-27

The first version. It goes with `amba-office-vue` 0.5.

### Added

- `Builder`, the plugin for Tauri 2: spreadsheets, Word documents and slide decks are opened, shown, edited and saved for
  the page's `OfficeEditor`. The window needs the permission `amba-office-tauri:default`.
- Files open by the system's dialogs, by the app (`Office::open`, and `Office::open_for` for one window), and by a path from
  the page in the folders of `allow_folder` or where a rule of the app (`allow`) says yes. Without these two no path opens.
- A page reads, changes and closes only the files that it opened or that the app opened for it.
- Before each change a copy of the file is kept for undo: at most 200 copies and 500 MB for a file, 2 GB in all.
  `revisions` chooses another folder or other `Limits`.
- The page hears when another program changes or removes an open file. Such a file is not written over.
- An app that is made to quit waits up to 30 seconds for a running write. `Office::may_close` tells whether a window can
  close.
- `locale` for numbers and dates; without it the region of the computer counts.
- Limits for huge files, none by default beyond 200 MB for a sheet and 300 MB for a document or a deck: `max_file_bytes`,
  `max_document_xml_bytes`, `max_pages`, `max_slides` and `read_time`.
- `lean_memory()` makes macOS take back the memory of closed files.
- Features `bundled-fonts`, `fallback-fonts`, `pdf`, `legacy` and `encryption`, all on by default. An app without some of
  them is smaller, and the page says what it does not open.
