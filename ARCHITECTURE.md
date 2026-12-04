# Architecture

This document is for contributors. It explains how the crate is put together, which
invariants every change must keep, and where the tests live. The user-facing overview is the
[README](README.md); API details are in the rustdoc of each module.

## Two paths through one crate

The crate serves two very different callers:

- **Editors** (an AI agent or a person) change an existing file. Correctness matters more than
  speed: the output must be the original file plus exactly the requested changes.
- **Viewers** paint a file on screen, for example a canvas grid. Speed matters: the first
  screen of a multi-megabyte workbook should appear in well under a second, and scrolling
  must not re-read the file.

They share the low-level pieces (zip, XML, A1 references, colours, number formats) but not
their data models.

```mermaid
flowchart LR
    F[(xlsx / docx / pptx bytes)]

    subgraph Edit path
        P[opc::Parts<br/>part store]
        E[xlsx::Workbook / docx::Document / pptx::Deck<br/>op batch → apply]
        R[xlsx::recalc<br/>cached values]
        S[EditScope / DocScope / DeckScope<br/>declared changes]
        G[gate / gate_docx / gate_pptx]
    end

    subgraph View path
        V[xlsx::view::ViewWorkbook<br/>streaming reader]
        ST[xlsx::style_table + numfmt + color]
        CF[xlsx::cond_format]
        PC[xlsx::paint::paint_cell]
        T[xlsx::tile_codec<br/>tile v1 bytes]
    end

    F --> P --> E --> R --> O[(output bytes)]
    E --> S
    F --> G
    O --> G
    S --> G --> OK{ok?}
    OK -- yes --> W[host writes the file]
    OK -- no --> X[reject, original untouched]

    F --> V --> PC
    ST --> PC
    CF --> PC
    PC --> T --> C[canvas viewer]
```

## Edit path

### OPC part store (`opc`)

An Office file is an OPC package: a zip of XML parts tied together by `[Content_Types].xml`
and `_rels/*.rels`. [`opc::Parts`](src/opc.rs) holds the original zip and a cache of the parts
an operation has asked for. Asking for a part parses it into a small DOM
([`verifier::xml`](src/verifier/xml.rs)); `touch` marks it dirty. On `finish`, only dirty parts whose
serialised bytes actually changed are written; **every other entry is copied raw** from the
original zip, so unknown parts, extensions and binary payloads survive unchanged.

### Format engines (`xlsx`, `docx`, `pptx`)

Each engine wraps `Parts` with format knowledge:

- [`xlsx::Workbook`](src/xlsx/mod.rs): cells, shared strings, styles, row and column
  structure with reference shifting in formulas, names, tables, conditional formats,
  validation, charts.
- [`docx::Document`](src/docx/mod.rs): body blocks with their origin (index in the original
  body, or new), run-preserving text replacement, tracked changes, tables, sections, headers
  and footers, page setup (`set_page`) and formatting of existing paragraphs and runs
  (`format_paragraphs`, `format_runs`, `insert_page_break`).
- [`pptx::Deck`](src/pptx/mod.rs): slides, the shape tree, text bodies, tables, pictures,
  native charts and their embedded workbooks (edited through the xlsx engine).

Edits arrive as a JSON **op batch** (`ops` modules: one `serde` enum per format, tolerant of
common near-miss shapes, with all errors reported together). `apply` runs the batch and
records what it declared it would change in a **scope** (`xlsx::scope::EditScope`, and the
docx and pptx equivalents). The `edit`, `edit_docx` and `edit_pptx` modules are the in-memory
entry points: apply ops, recalculate (xlsx), save.

### Recalculation (`xlsx::recalc`, `evaluator`)

After an xlsx edit, formula cells whose inputs changed get new cached values from the
crate's evaluator, so viewers that do not calculate show correct numbers. The workbook is also
flagged for a full recalculation on load, so Excel recomputes anyway.

### Verification gates (`gate`, `gate_docx`, `gate_pptx`)

A gate takes `(original bytes, output bytes, scope)` and returns a report. It builds the
expected model from the original plus the declared changes and compares it with the model of
the output. The output is rejected when:

- the package does not open, an XML part is not well-formed, content types or relationships
  are inconsistent, or parts became orphaned;
- a formula the batch wrote does not parse;
- the semantic diff contains anything the scope did not declare (a cell, a block, a shape, a
  slide property, a style id);
- in docx, section properties changed beyond declared header/footer references and the
  page size and margins (`w:pgSz`, `w:pgMar`) of sections `set_page` declared
  (`DocScope::page_setup`);
- for tracked changes in docx: "accept all" does not equal the untracked result;
- for pptx charts: cached values disagree with the embedded workbook.

The report also counts byte-identical parts, so tests can assert that an edit touched only the
parts it should.

Pivot tables are kept, not computed: their parts stay byte-identical, rows or columns inserted
or deleted outside a pivot move its location, and edits inside one are refused.
`examples/pivot_eval.rs` drives `pnpm run eval:pivot` in AMBA (pivot features of the public
corpora, and what display, save, the agent read and a cache-record refresh do with them).

### Layout estimates (`layout`, `fonts`)

(`fonts` also holds the bundled metric-compatible faces of the text engine, below.)

`layout` measures text in docx blocks and pptx shapes to find overflow, using the bundled Noto
Sans metrics (`fonts`) and per-family width factors. It is an estimate for checking generated
documents, not a page layout engine.

## View path (xlsx)

### Reader (`xlsx::view`)

`ViewWorkbook::open` reads the package once and parses only what every view needs: the sheet
list, shared strings, the 1904 flag and the number format of each style. A worksheet is parsed
on first use by a single streaming `quick-xml` pass (no DOM) into a sparse, row-major cell
store (`ViewSheet`), then cached. Shared formulas are kept as groups and expanded per cell on
request, translating references on characters, never bytes.

Automatic row heights (`xlsx/view/autosize.rs`) follow Excel: Calibri and Cambria rows up to
22 pt come from the fonts' win metrics with GDI's rounding (this reproduces Excel's Calibri
table), larger sizes and other fonts use Excel's measured Calibri table, and wrapped Calibri
and Cambria text is broken into lines by the text engine with the bundled faces.

### Styles, number formats, conditional formats

- `xlsx::style_table::StyleTable` resolves `cellXfs` into self-contained `CellStyle`s with
  every colour already RGBA (`color` handles theme, tint and the indexed palette).
- `numfmt` turns `(value, format code, locale)` into display text, plus a colour, alignment
  hint and fill character.
- `xlsx::cond_format` parses rules and returns the differential formats that apply to a cell.
- `xlsx::paint::paint_cell` combines all three into what a viewer paints for one cell.

### Tiles (`xlsx::tile_codec`)

A tile is a rectangular window of a sheet with everything needed to paint it: display text,
a per-tile string table, a per-tile style table resolved to RGBA, merges, sizes and hidden
rows and columns. The binary format (version 1, little-endian) is specified in the module
docs; `tests/fixtures/tile_v1.bin` pins it, and an independent TypeScript decoder in the host
app reads the same golden file. Viewers never format numbers or resolve styles themselves.
`xlsx::tile_text` writes the same format for a plain text grid (a CSV file): one default
style, text cells with their General alignment, no merges or frozen pane.

### Grid hit testing (`xlsx::view::SheetGrid`)

`SheetLayout::grid` lays a sheet layout out in CSS pixels exactly as the host's canvas grid
draws it (column widths by `col_width_px`, the default column from the layout's
`default_col_width_px`, row runs as read including auto-fitted heights, row heights in points at 96 dpi, hidden
rows and columns at 0 px, blank padding past the content, header bands, frozen panes);
`SheetGrid::hit` and `SheetLayout::cell_at` map a view point to a cell, a row or column header
or the corner, a merge answering its top-left cell. `tests/fixtures/sheet_hit_cases.json` is a
case table run by both the crate and the host's TypeScript geometry, so the two cannot drift.

## Locations (`location`)

`Location` is a place in a document independent of pixels and of any host: cells of a sheet
(tab name + A1 range), a page, a character span of a paragraph, or a slide with an optional
shape id. Indexes are 0-based; text offsets count Unicode scalar values. Grid viewers get one
from a hit test; page and slide viewers from display list hit regions. What a host does with a
location (links, comments, chat) stays in the host.

## Activity targets (`activity`)

Where an agent's edit lands, for a viewer that follows it. `intent_*` map an op batch to
`Target`s (sheet + normalised A1 ranges, a docx block span, slides + shapes) with a closed
`SummaryKey` and args, without reading the file: a small running state replays the batch's own
row/column inserts and deletes, sheet renames and block/slide moves, and falls back to a
coarser place (the sheet, a docx target without a span) when a shift needs the file.
`resolve_docx` places content-addressed docx targets (heading, anchor, table) from the bytes.
`applied_*` read the gate's scope (`EditScope`, `DocScope`, `DeckScope`), so they report what
the gate allowed to change, not which op changed it. A `TargetSet` merges, dedupes and caps
(20 targets, 16 ranges each).

## Text and display lists (shared by all three formats)

### Text engine (`text`)

One layout engine for cell text, Word paragraphs and slide text: fonts from a `FontLibrary`
(bundled faces, an Office alias table, per-character fallback), shaping with `rustybuzz`
(so Vietnamese stacked diacritics are positioned by the font), UAX #14 line breaking, tabs,
alignment and justification. Line breaks and glyph positions are computed in Rust, so they
are identical on every platform. Output is lines of `GlyphSpan`s that carry both glyph ids
with positions (for raster and PDF) and their text with a CSS font (for a canvas
`fillText`).

Fonts (feature `bundled-fonts`, on by default): besides Noto Sans and Fira Mono the crate
bundles the metric-compatible stand-ins for Office's common fonts, four faces each and
unmodified (`fonts/README.md`: OFL 1.1, Reserved Font Names "Carlito", "Liberation",
"Arimo", "Tinos" and "Cousine", so no subsetting): Carlito for Calibri, Caladea for Cambria
(faces 2–9), and Liberation Sans, Serif and Mono for Arial, Times New Roman and Courier New
(faces 10–21, appended so earlier ids never move). The alias table resolves those families
(and Helvetica, Times, Courier) to real faces with real bold and italic when the Office font
itself is not loaded; characters Caladea lacks (most Vietnamese letters) fall back to Noto
Sans per grapheme. About 7 MB in all.
Runs are shaped without pair kerning unless `RunStyle::kerning` asks for it, as Word does;
a canvas drawing the spans should set `ctx.fontKerning = "none"` for the same reason.

Calibration (TASK-770, TASK-772): `examples/text_calibration.rs` writes docx paragraphs
(Calibri, Cambria, Arial, Times New Roman and Courier New, 9/11/14 pt, 150/260/420 pt wide,
English and Vietnamese, left and justified) and our lines; `pnpm run fidelity:text` converts them with ONLYOFFICE `x2t` and compares line breaks
and widths with pdf.js. Results are in the M122 plan; the remaining differences are a
near-tie (a line 0.03 pt under the width that ONLYOFFICE breaks earlier), Carlito text about
0.1 pt per 260 pt narrower in ONLYOFFICE, and the fallback face for Vietnamese Cambria text
(ONLYOFFICE uses Arial, we use Noto Sans). Liberation against the Office fonts (TASK-772):
identical line breaks in every Arial, Times New Roman and Courier New paragraph, mean width
error 0.02–0.08 pt.

### Display list (`display`)

Layout code turns a page, slide or tile into a `DisplayList` once; every output only draws
it:

```mermaid
flowchart LR
    L[layout: text / pages / slides / charts] --> B[DisplayListBuilder]
    B --> D[DisplayList<br/>rects, paths, glyph runs, images,<br/>clip / transform / opacity stack]
    D --> R[display::render_png<br/>tiny-skia, glyph outlines]
    D --> E[display::encode<br/>AMBD v1/v2 bytes] --> C[canvas painter in a WebView]
    D --> P[display::pdf::render_pdf<br/>PDF, embedded font subsets]
```

- The model is flat: items in drawing order, plus push/pop items for clips (rectangle or
  path), affine transforms and opacity groups, which nest like a stack (a canvas maps them to
  `save()`/`restore()`). Coordinates are points, y down; colours are `color::Rgba`.
- Resources are tables by id: fonts (`text::ResolvedFont`: what a canvas needs for its CSS
  `font`, plus the face a rasteriser draws) and images (bytes plus media type, deduplicated).
- `DisplayListBuilder::paragraph` is the adapter from text engine output: highlights, glyph
  runs, underline and strike-through rectangles, in the order the text renderer draws them.
  `text::render_png` itself now builds a display list and draws it, so there is one raster
  path for glyphs.
- The raster draws glyphs from the font outlines (no system font), caches outlines per
  render, decodes PNG images, and bounds memory on hostile input (pixmap size cap, opacity
  layers capped, deeper groups fall back to per-item alpha).
- Hit regions (`DisplayListBuilder::region`, `DisplayList::hit`) tag page rectangles with
  a `Location`; they draw nothing and are not affected by transforms. A list with regions
  encodes as `AMBD` version 2 (version 1 plus a regions section after the items); a list
  without them still encodes as version 1, byte for byte, and `decode` reads both
  (`tests/fixtures/display_v2.bin` pins version 2).
- `display::codec` specifies the binary format `AMBD` version 1 in its module docs, in the
  style of the tile format: little-endian, no alignment, string table, resource tables, then
  an opcode stream, so a `DataView` decoder is a short loop. `tests/fixtures/display_v1.bin`
  pins it. `decode` rejects malformed input (truncation, bad opcodes or enum values, indexes
  out of range, non-finite numbers, unbalanced pushes, counts larger than the input could
  hold) without panicking.
- `display::pdf::render_pdf` writes one PDF page per list with the raster's semantics (S2
  follow-up, done). The page content starts with a y flip, so list coordinates are used as
  they are; clips and transforms are `q … Q` pairs; an opacity group is a transparency-group
  form XObject painted with an `ExtGState` alpha (colour alpha uses `ExtGState` too); PNG
  images are RGB XObjects with an alpha soft mask, stored once and cropped by a clip. Hit
  regions draw nothing and are not links.
- Text in the PDF is real text. Each face (and `wght` of a variable face) is one Type 0
  font (`Identity-H`, `CIDFontType2`) whose TrueType program is a subset made with
  `allsorts`; the bundled variable Noto Sans is first instanced at the run's `wght`, so
  bold is its real bold design. Glyphs sit at the run's exact positions (a text matrix per
  run, `TJ` adjustments per glyph). Runs carry no cluster map, so `ToUnicode` strings come
  from aligning the glyphs with the run's text through the font's cmap in NFD; a glyph gets
  one CID per text it stands for (`CIDToGIDMap`), and a mark drawn as its own glyph is
  folded into its base letter's CID and drawn as an outline, so Vietnamese copies as composed
  letters. Runs the map still cannot reproduce get an `/ActualText` span. Synthetic bold
  and italic use the raster's stroke width and slant. Faces with CFF outlines are drawn as
  outlines inside an `/ActualText` span. `lopdf` writes the objects and a classic xref
  table; output is deterministic (no date unless asked for).
- The host app has the canvas side (TASK-769): a TypeScript `AMBD` v1/v2 decoder, a canvas
  painter and `hitTest` in `src/components/office/display/` (like the tile decoder). Parity:
  the crate test `display::tests::parity` dumps the decoded goldens and a `DisplayList::hit`
  case table to `tests/fixtures/display_v{1,2}.json`, which the TypeScript specs compare
  against. The Word and slide viewers will use it.

### Word pages (`docx_layout`)

`layout_docx` is the print view of a Word document, built on the two layers above:

- `read` opens the package once (through `opc::Parts`, read-only) and resolves everything
  that does not need measuring: styles (`styles`: document defaults, table style, paragraph
  style chain, list level, direct formatting; character styles; theme fonts and colours via
  `xlsx::style_table::Theme`; table style conditional parts by `w:tblLook`), list labels
  (`numbering`: counters per abstract definition in document order, start overrides,
  restarts, legal style), sections with their text columns (`section`), header and footer
  stories, page-number fields, footnotes and endnotes in reference order with their numbers
  (`notes`), inline pictures and floating objects with their text boxes (`drawing`), and
  tables (`read_table`). Lengths become points here (`props`). `images` reads the pictures
  and turns JPEG into PNG (the `image` crate decodes it) at most 200 dpi at the size shown.
- `measure` turns each paragraph into segments (split at page and column breaks inside it)
  laid out by the text engine at the column or cell width. An inline picture is a
  one-character placeholder run widened by letter spacing, so the engine breaks lines around
  it; the line then grows so the picture sits on the baseline. Beside floating objects a
  paragraph is laid out piece by piece, each piece with the indents its band of lines
  leaves free. `table` measures cells (nested tables recursively, one cell line per nested
  row), merges and row heights and cuts rows into fragments line by line.
- `flow` places blocks on pages and in columns, measuring each at the width of the column it
  goes into (cached per width): keep with next, keep lines, widow and orphan control,
  page-break-before, section starts and page numbering, column regions (a continuous
  section starts a new one below the last). `place` fits lines together with the footnotes
  they reference (`footnotes`: whole notes, the last one split with the rest carried to the
  next page), places anchored objects and wraps lines around them (`floats`), places table
  row fragments with repeated header rows, and endnotes. `pages` starts and finishes pages
  (column lines, the footnote area) and draws headers and footers last, when `NUMPAGES` is
  known; `stack` lays out headers, footers and text boxes as one box. Every body paragraph
  piece is recorded as a `ParagraphFragment` and a hit region, headings as the document
  map. Objects behind the text are moved to just above the page fill when a page is done.

Placement is forward only, except for column balancing: at the first block boundary of a
page in a section followed by a continuous section, the rest of the section is placed in
"dry runs" that only move the cursor (no drawing, no new page), first to see whether it
ends on this page, then in a binary search for the shortest column height that holds it;
the content is then placed once at that height. `PAGE` fields in the body are measured for
the page they land on; a body with `NUMPAGES` or `SECTIONPAGES` is laid out twice, the
second time with the page counts of the first. The result is deterministic. Tests build
synthetic packages in memory (`docx_layout/tests/fixture.rs`; Vietnamese notes to
financial statements in `thuyet_minh.rs`; columns, notes, floating objects and nested
tables in `columns.rs`, `objects.rs` and `samples.rs`).
`examples/docx_pages.rs` writes a PDF and PNGs of any `.docx` for comparing with another
renderer; `examples/docx_lines.rs` prints each page's text lines as JSON for the docx
fidelity harness (`pnpm run fidelity:docx` in AMBA: page counts and lines per page against
ONLYOFFICE's converter); `examples/doc_render.rs` does the same for a `.doc` through its twin
and writes the pages as a PDF for `pnpm run fidelity:doc` (pixel and line scores of real .doc
files against x2t, split into converter and layout defects). Not yet: text on both sides of a floating object, wrapping above
the anchor paragraph or inside table cells, group shapes and VML, footnotes per column.

## Binary formats: `cfb`

The legacy Office formats (.xls, .doc, .ppt) are compound files ([MS-CFB]). `cfb` is the one
module that reads and writes them; the format readers sit on top of it.

- **Reader.** `Compound::open(bytes, &Limits)` reads the header, DIFAT, FAT, directory and mini
  stream into owned tables and reads stream bytes on demand. It is lenient where real files
  are untidy (directory siblings out of name order: children are found by walking the links;
  a chain shorter than the declared size returns what is there; a short last sector) and
  strict where data would be ambiguous (a chain that cycles or leaves the file, a stream
  larger than the file, a mini sector outside the mini stream). Cycles are found with Brent's
  algorithm, so no per-chain allocation is needed. Every walk is bounded by the number of
  sectors in the file, directory walks are iterative with a visited set.
- **Writer.** `Writer` lays out version 3 files: directory, mini FAT, mini stream, large
  streams, FAT, DIFAT. Each storage's children are sorted by the CFB name order and linked as
  a balanced tree whose last level is red when incomplete, a valid red-black tree that strict
  readers accept. `Writer::copy_of` re-containers a file without losing streams, CLSIDs,
  state bits or times.
- **Validator.** `validate` reports cross-linked, cyclic and unterminated chains, stream
  sizes against chains, header counts, and directory links, order and colors, as errors or
  warnings. Excel and Word write out-of-order directories, so that is a warning.
- **Property sets.** `propset` reads and writes `\u{5}SummaryInformation` ([MS-OLEPS]).
- **Tests.** Round trips over stream sizes at the 64, 512 and 4096 boundaries, 109+ FAT
  sectors (DIFAT), 1,000 entries, hostile inputs, 10,000 mutated seeds (stable test) and the
  `cfb_read`, `cfb_roundtrip` fuzz targets. The `cfb` crate (dev-dependency `cfb_ref`) is
  the strict independent reader.

## Binary formats: `odraw` and `ppt`

- **`odraw`** ([MS-ODRAW]) reads the OfficeArt drawings that .ppt, .doc and .xls share. The
  record tree borrows the input and keeps each record's raw bytes, so a writer (B4) can copy
  untouched containers byte-identical. Shapes come with their merged property tables and the
  host's client anchor, client data and client text box as uninterpreted records; the host
  format interprets them. `to_dml` returns `a:` fragments (transform, preset geometry, fill,
  line, shadow, body insets) that each host wraps in its own shape element. The BLIP store
  resolves a picture either embedded (.xls) or from the host's delay stream (.ppt
  `Pictures`, .doc `Data`). Limits: nesting 32, 1,000,000 records, 64 MB inflated metafile.
- **`ppt`** ([MS-PPT]) bridges a presentation into a pptx package, read-only. The edit chain
  from `Current User` is walked newest first with a visited set, merging persist directories
  (newer ids win), so fast-saved files read as shown. Main masters become slide masters with
  `txStyles` from `TxMasterStyleAtom`; title masters become layouts. Text runs carry their
  resolved formatting (master style for the text type, then the run's own), so the viewer
  does not depend on pptx inheritance matching PowerPoint 97's. Tables (groups with
  `tableProperties`) become `a:tbl` only when their cells tile a grid exactly. Metafiles are
  drawn as labelled boxes (D7). Tests: a test-only writer (`ppt::test_writer`) cross-checked
  with ONLYOFFICE's x2t, 10,000 mutated streams, and the `odraw_read`, `ppt_read` fuzz targets.

## Binary formats: `doc` (Word 97–2003, read)

`doc::convert(bytes)` reads a `.doc` into a docx package, so `docx_layout`, the Word page
view and the agent's text reader open it unchanged (read-only). Stage B2a of the binary plan.

- **Streams.** `cfb` gives `WordDocument` and the table stream (`0Table`/`1Table`); the FIB
  (`fib.rs`) gives the version, flags, story lengths and the `fc/lcb` pairs.
- **Text.** The piece table (`piece.rs`) maps CPs to UTF-16 or 8-bit (Windows-1252) bytes,
  including fast-saved files whose pieces are out of order; a complex `Prm` adds the sprms of
  its `Prc` to the piece.
- **Properties.** CHPX/PAPX pages (`fkp.rs`) are looked up by the FC of each character and
  paragraph mark; sprms (`sprm.rs`) build character, paragraph, row (`TAP`) and section
  properties; toggles resolve against the style chain (`stsh.rs`). Lists come from
  `PlfLst`/`PlfLfo` (`lists.rs`).
- **Model and output.** `model.rs` keeps paragraphs with their CP ranges and the CP range of
  every story, which the later save stage needs; `xml.rs` writes document, styles and
  numbering parts. Field codes are hidden and results shown; headers, notes, comments, text
  boxes, pictures and tracked changes are listed in `Report::left` (stage B2b).
- **Tests.** Unit tests per structure on files from `doc::test_writer` (one UTF-16 piece, one
  8-bit piece, a fast-saved variant), a layout check (two pages, the second landscape), limit
  tests (2^20 pieces, field depth 64), 10,200 mutated seeds (stable test) and the `doc_read`
  fuzz target. ONLYOFFICE x2t (run outside the crate) converts the same synthetic files to the
  same text, paragraphs, styles, table shape and list labels.

## Planned

- **Fewer readers in the gates.** The xlsx gate still opens the edited file with `calamine`
  as an independent second reader.

## Invariants

1. **Untouched parts are byte-identical.** No edit may re-serialise a part it did not change.
2. **Nothing outside the declared scope changes.** If an operation needs to change something,
   it declares it in the scope; the gate is never loosened to make a test pass.
3. **Every write is gated.** The in-memory edit functions never write files. The host writes
   only after the gate reports `ok`.
4. **Hostile files are errors, not crashes.** No panic, unbounded allocation, file access or
   network access driven by file content.
5. **Strings are characters.** Formula translation, text replacement and shared-formula
   expansion work on characters; non-ASCII text (Vietnamese, CJK) must never be split inside
   a code point.
6. **Binary formats are versioned and specified.** Changing the bytes means a new version or a
   compatible extension, an updated spec in the module docs, and a regenerated golden file.
7. **No application dependency.** The crate never depends on a UI framework, an app's storage
   or an LLM provider. Host-specific behaviour enters through plain data or small traits.
8. **Coordinates are explicit.** View APIs are 0-based (`row`, `col`); A1 references are
   1-based; widths are in characters and heights in points unless a name says otherwise.

## Background (while the crate lives in the AMBA repository)

Module docs and comments still cite decision records and task numbers of the AMBA desktop app,
where the crate was born. They live in that repository under `docs/DECISIONS/` and
`.agent/PLAN/`:

| Reference | Topic |
|---|---|
| ADR-054 | Formula evaluator for cached values |
| ADR-065 | Render and layout checks for verification |
| ADR-066 | In-place xlsx patch engine ("engine A") |
| ADR-067 | Verification gate for office edits |
| ADR-092 | This crate and canvas viewers |
| TASK-4xx … 7xx | The task that introduced a behaviour, for history only |

The export to the standalone repository replaces these references with self-contained
explanations; new code should explain itself without them.

## Where tests live

| What | Where |
|---|---|
| Unit and integration tests | `#[cfg(test)]` modules next to the code: `tests.rs`, `tests_*.rs`, `*_tests.rs` |
| Synthetic fixtures | built in memory: `xlsx/view/corpus.rs`, `*/test_support.rs` (also exported behind the `test-support` feature for the host's own tests); seven generated files in `tests/corpus/` |
| Golden binaries | `tests/fixtures/` |
| Benchmarks | `#[ignore]` tests, run with `--release -- --ignored` |
| Doc examples | rustdoc of each module, and the README (`cargo test --doc`) |
