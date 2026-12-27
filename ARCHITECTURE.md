# Architecture

For contributors: how the crate is put together, which invariants every change keeps, and
where the tests live. Users start at the [README](README.md); API details are in each
module's rustdoc. Each section starts with a picture and a short summary; the details are in
the folded blocks below it.

## Layers above the crate

```mermaid
flowchart TB
    subgraph P[Products: one per app, never in this repo]
        direction LR
        P1[An office app<br/>own UI, own features]
        P2[A file browser<br/>read-only preview]
        P3[Any other app]
    end

    subgraph R[Renderers: thin, one per UI technology]
        direction LR
        R1[TS canvas<br/>reference renderer]
        R2[Rust native GUI<br/>egui · iced · wgpu]
        R3[Other stacks<br/>WASM · Swift · Kotlin]
    end

    K{{Contract: DisplayList or AMBD bytes<br/>plus input events}}

    S[Session: amba-office-session<br/>open files · versions · locks · undo · plans]

    V[View layer: amba-office-view<br/>hit-test · caret · selection in a page of text<br/>pure Rust, builds for wasm32]

    C[Core: amba-office<br/>read · edit · save · layout · PDF · preview]

    P1 --> R1
    P2 --> R1
    P3 --> R2 & R3
    R1 & R2 & R3 --> K --> S --> C
    S --> V
    R3 -. caret in the page .-> V
    P2 -. thumbnail · PDF .-> C
```

`amba-office` is the bottom layer of a stack in which every UI technology is just a renderer:

- **Core (`amba-office`, the root of this repository).** Reads, edits, saves and lays out the files and produces a
  `DisplayList` (`display`), which is written as AMBD bytes, PNG or PDF. It has no UI code and
  no app state.
- **View layer ([`amba-office-view`](crates/amba-office-view/README.md)).** Where a click lands in a
  page of text, where the caret stands, where the arrow keys take it, and what a selection covers.
  Pure Rust with no dependencies and no UI toolkit, so it also builds for wasm32. The viewport and
  the selection of a spreadsheet are still in the renderers and move here one slice at a time.
- **Session ([`amba-office-session`](crates/amba-office-session/README.md)).** The files a person has
  open: views of them, edits planned from what a person does, one lock per file, version checks and
  undo. It asks the app through ports for fonts, a store of old versions, and who else is working on
  a file. No UI framework and no async runtime.
- **Renderers.** They paint the `DisplayList` and forward input events to the layers below.
  They lay out no text of their own: the lines and their places come from the core. The
  reference renderer is TypeScript on a 2D canvas, for WebView hosts. A Rust GUI, wgpu, Swift
  or Kotlin renderer works the same way. Native Rust renderers read the `DisplayList` struct;
  renderers in other languages decode AMBD, whose format is specified in `display::codec`.
- **Plugin ([`tauri-plugin-amba-office`](crates/tauri-plugin-amba-office/README.md)).** The session as
  the commands of an app on Tauri 2: with a store of undo copies, a watch for changes of other programs,
  and the system's dialogs. An app on something else calls the session itself.
- **Products.** Menus, UX and app features, such as an agent, live in the host app and never
  move down into the stack. [`amba-office-studio`](crates/amba-office-studio/README.md) is a small one,
  kept here as an example of how the parts go together.

A host can start at any level. To get thumbnails or PDF it calls the core directly (`preview`).
To show and edit documents it uses a renderer over the session. To build its own UI it writes a
renderer. The contract in the middle (the `DisplayList` or AMBD format plus the input events) is what keeps every renderer thin and their output the same.

## Map

```mermaid
flowchart TB
    subgraph ENTRY[Entry points]
        direction LR
        ED[edit · edit_docx · edit_pptx]
        GT[gate · gate_docx · gate_pptx]
        VW[xlsx::view · paint · tile_codec]
        LY[docx_layout · pptx_layout<br/>xlsx::print · markdown]
    end

    subgraph ENG[Format engines]
        direction LR
        XE[xlsx::Workbook<br/>recalc · evaluator]
        DE[docx::Document]
        PE[pptx::Deck]
    end

    subgraph SHARED[Shared building blocks]
        direction LR
        ST[style_table · numfmt · color<br/>cond_format]
        TX[text<br/>fonts · shaping · breaking]
        DL[display<br/>PNG · AMBD · PDF]
        LOC[location · activity]
    end

    subgraph CONT[Containers]
        direction LR
        OPC[opc::Parts<br/>zip · raw copy]
        ZL[zip_limits · zip_write]
        BR[xls · doc · ppt · xlsb · ods]
        CFB[cfb · odraw · offcrypto]
    end

    ED --> ENG
    GT --> ENG
    VW --> ST
    LY --> ST & TX
    TX --> DL
    ENG --> OPC --> ZL
    BR --> CFB
    BR -. twin: in-memory OOXML .-> OPC
```

| Layer | Owns | Never does |
|---|---|---|
| Entry points | the public functions a host calls | write files, hold app state |
| Format engines | the model of one format and its op batch | touch parts no op asked for |
| Shared blocks | styles, number formats, text, drawing | know which format they serve |
| Containers | zip and compound files, size limits, binary bridges | interpret document content |

## Two callers, two paths

```mermaid
flowchart LR
    F[(file bytes)]
    F --> EDIT
    F --> VIEW

    subgraph EDIT[Edit path: correctness first]
        direction TB
        E1[op batch] --> E2[engine applies] --> E3[recalc] --> E4[gate]
    end

    subgraph VIEW[View path: speed first]
        direction TB
        V1[stream one sheet] --> V2[resolve styles + formats] --> V3[tile / display list]
    end

    E4 -->|ok| SAVE[(host writes)]
    E4 -->|problems| REJ[original untouched]
    V3 --> CANVAS[canvas · PNG · PDF]
```

- **Editors** (an AI agent or a person) change an existing file: the output must be the
  original plus exactly the requested changes.
- **Viewers** paint a file: the first screen of a multi-megabyte workbook should appear in
  well under a second, and scrolling must not re-read the file.

They share the low-level pieces (zip, XML, A1 references, colours, number formats) but not
their data models.

## Edit path

```mermaid
sequenceDiagram
    autonumber
    participant H as Host
    participant O as ops::parse_ops
    participant W as Workbook / Document / Deck
    participant P as opc::Parts
    participant G as gate
    H->>O: JSON op batch
    O-->>H: typed ops (all errors at once)
    H->>W: apply(ops)
    W->>P: part("xl/worksheets/sheet1.xml")
    P-->>W: small DOM (parsed on demand)
    W->>P: touch(part)
    Note over W: record every declared change<br/>in the scope
    W->>P: finish()
    Note over P: write dirty parts that changed,<br/>copy every other zip entry raw
    P-->>H: output bytes + scope
    H->>G: original, output, scope
    G-->>H: report { ok, problems, parts_identical }
```

| Module | Role |
|---|---|
| [`opc`](src/opc.rs) | the part store: original zip + parsed parts; only dirty, changed parts are re-serialised |
| [`xlsx`](src/xlsx/mod.rs) | cells, shared strings, styles, row/column shifts in formulas, names, tables, conditional formats, validation, charts |
| [`docx`](src/docx/mod.rs) | body blocks with their origin, run-preserving replace, tracked changes, tables, sections, headers/footers, page setup |
| [`pptx`](src/pptx/mod.rs) | slides, shape tree, text, tables, pictures, native charts (their workbooks go through the xlsx engine) |
| `*::ops` | one `serde` enum per format, tolerant of near-miss shapes, all errors reported together |
| `*::scope` | what a batch declared: `EditScope`, `DocScope`, `DeckScope` |
| [`xlsx::recalc`](src/xlsx/recalc.rs), [`evaluator`](src/evaluator.rs) | new cached values for formulas whose inputs changed; the file is also flagged for full recalc on load |

### The gate

```mermaid
flowchart TD
    IN[original + output + scope] --> A{package opens?<br/>XML well-formed?<br/>content types, rels consistent?}
    A -- no --> X[❌ reject]
    A -- yes --> B{formulas the batch wrote parse?}
    B -- no --> X
    B -- yes --> C[expected = original model + declared changes]
    C --> D{semantic diff of output<br/>⊆ scope?}
    D -- no --> X
    D -- yes --> E{format checks}
    E -->|docx tracked| E1{accept all == untracked edit?}
    E -->|pptx charts| E2{cached values == embedded workbook?}
    E -->|docx sections| E3{only declared header/footer refs,<br/>pgSz, pgMar changed?}
    E1 & E2 & E3 -- no --> X
    E1 & E2 & E3 -- yes --> OK[✅ ok + count of byte-identical parts]
```

<details>
<summary>Gate details</summary>

- The semantic diff covers cells, blocks, shapes, slide properties and style ids. Anything
  not in the scope fails, and the gate is never loosened to make a test pass.
- Orphaned parts fail.
- In docx, section properties may change only in declared header/footer references and in
  the page size and margins (`w:pgSz`, `w:pgMar`) of sections that `set_page` declared
  (`DocScope::page_setup`). New revisions must carry the scope's author
  (`DocScope::revision_author`).
- Pivot tables are kept, not computed: their parts stay byte-identical, rows or columns
  inserted or deleted outside a pivot move its location, and edits inside one are refused.
- The report counts byte-identical parts, so tests assert that an edit touched only the parts
  it should.
- The xlsx gate still opens the output with `calamine` as an independent second reader.

</details>

### Layout estimates (`layout`)

`layout` measures text in docx blocks and pptx shapes with the bundled Noto Sans metrics and
per-family width factors, to flag overflow in generated documents. It is an estimate, not a
page layout engine (that is [`docx_layout`](#word-pages-docx_layout)).

## View path (xlsx)

```mermaid
flowchart LR
    F[(xlsx bytes)] --> O[ViewWorkbook::open<br/>sheet list · shared strings<br/>1904 flag · style numfmts]
    O --> S[sheet_at i<br/>one quick-xml pass, no DOM<br/>→ sparse ViewSheet, cached]
    S --> PC[paint_cell]
    ST[StyleTable<br/>cellXfs → RGBA] --> PC
    NF[numfmt<br/>value + code + locale → text] --> PC
    CF[cond_format<br/>differential formats] --> PC
    PC --> T[tile_codec<br/>tile v1 bytes]
    S --> G[SheetGrid<br/>CSS px · hit test]
    T --> C[canvas grid]
    G --> C
```

| Piece | What it guarantees |
|---|---|
| `ViewSheet` | parsed once per sheet; shared formulas kept as groups, expanded per cell on characters |
| `autosize` | Excel row heights: Calibri/Cambria up to 22 pt from win metrics with GDI rounding, Excel's table above, wrapped lines measured with the bundled fonts |
| `StyleTable` | self-contained `CellStyle`s, every colour already RGBA (theme, tint, indexed palette) |
| `numfmt` | display text plus colour, alignment hint and fill character; en-US and vi-VN |
| `tile_codec` | a window of a sheet with everything to paint it; viewers never format or resolve styles |
| `SheetGrid` | the same pixel geometry as the host's canvas grid |

<details>
<summary>Tile and grid details</summary>

- A tile carries display text, a per-tile string table, a per-tile style table resolved to
  RGBA, merges, sizes and hidden rows and columns. The binary format (version 1,
  little-endian) is specified in the module docs; `tests/fixtures/tile_v1.bin` pins it, and
  an independent TypeScript decoder in the host reads the same golden file.
- `xlsx::tile_text` writes the same format for a plain text grid (a CSV file): one default
  style, text cells with their General alignment, no merges or frozen pane.
- `SheetLayout::grid` lays a sheet out in CSS pixels: column widths by `col_width_px`, row
  heights in points at 96 dpi, hidden rows and columns at 0 px, blank padding past the
  content, header bands, frozen panes. `SheetGrid::hit` and `SheetLayout::cell_at` map a
  point to a cell, a header or the corner; a merge answers its top-left cell.
  `tests/fixtures/sheet_hit_cases.json` is run by both the crate and the host's TypeScript
  geometry, so the two cannot drift.

</details>

## Text and display lists (all formats)

```mermaid
flowchart LR
    subgraph TEXT[text]
        FL[FontLibrary<br/>bundled faces · Office aliases<br/>per-grapheme fallback] --> SH[rustybuzz shaping]
        SH --> BR[UAX 14 breaking<br/>tabs · align · justify]
        BR --> GS[lines of GlyphSpans<br/>glyph ids + text + CSS font]
    end
    L[layout: cells · pages · slides · charts] --> TEXT
    GS --> B[DisplayListBuilder]
    L --> B
    B --> D[DisplayList<br/>rects · paths · glyph runs · images<br/>clip / transform / opacity stack<br/>hit regions → Location]
    D --> R[render_png<br/>tiny-skia]
    D --> E[encode<br/>AMBD v1 / v2] --> C[canvas in a WebView]
    D --> P[pdf::render_pdf<br/>embedded font subsets]
```

Layout runs once; every output only draws the list. Line breaks and glyph positions are
computed in Rust, so they are identical on every platform.

<details>
<summary>Text engine details</summary>

- Shaping with `rustybuzz` positions Vietnamese stacked diacritics by the font.
- Bundled fonts (feature `bundled-fonts`, on by default): Noto Sans and Fira Mono, plus
  unmodified metric-compatible stand-ins for Office's common fonts: Carlito (Calibri),
  Caladea (Cambria) and Liberation Sans, Serif and Mono (Arial, Times New Roman, Courier
  New), four faces each. Face ids are append-only, so earlier ids never move. Reserved Font
  Names forbid subsetting the bundled copies; see `fonts/README.md`. About 7 MB in all.
- The alias table resolves those families (and Helvetica, Times, Courier) to real bold and
  italic faces when the Office font is not loaded; characters Caladea lacks (most Vietnamese
  letters) fall back to Noto Sans per grapheme.
- Runs are shaped without pair kerning unless `RunStyle::kerning` asks for it, as Word does;
  a canvas drawing the spans should set `ctx.fontKerning = "none"`.
- Calibration (`examples/text_calibration.rs`) compares our line breaks and widths with
  another renderer: identical breaks for Arial, Times New Roman and Courier New paragraphs
  via Liberation, mean width error 0.02–0.08 pt.

</details>

<details>
<summary>Display list, AMBD and PDF details</summary>

- **Model.** Items in drawing order plus push/pop items for clips (rectangle or path),
  affine transforms and opacity groups, nesting like a stack (a canvas maps them to
  `save()`/`restore()`). Points, y down; colours are `color::Rgba`. Fonts and images are
  tables by id; images are deduplicated.
- **Raster.** Glyphs drawn from font outlines (no system font), outlines cached per render;
  memory bounded on hostile input (pixmap cap, opacity layers capped, deeper groups fall
  back to per-item alpha). `text::render_png` itself builds a display list, so there is one
  raster path.
- **Hit regions.** `DisplayListBuilder::region` tags rectangles with a `Location`; they draw
  nothing. A list with regions encodes as `AMBD` v2, without them as v1 byte for byte.
- **AMBD codec.** Little-endian, no alignment, string table, resource tables, opcode stream,
  so a `DataView` decoder is a short loop. Specified in `display::codec`; pinned by
  `tests/fixtures/display_v{1,2}.bin`. `decode` rejects truncation, bad opcodes, out-of-range
  indexes, non-finite numbers, unbalanced pushes and impossible counts without panicking.
  `display::tests::parity` dumps decoded goldens to JSON for the host's TypeScript decoder.
- **PDF.** One page per list with the raster's semantics: a y flip, `q … Q` for clips and
  transforms, transparency-group XObjects for opacity, PNG as RGB plus soft mask, JPEG kept
  as DCT. Text is real text: one Type 0 font per face (`Identity-H`, `CIDFontType2`) with an
  `allsorts` subset; variable Noto Sans is instanced at the run's `wght`. `ToUnicode` comes
  from aligning glyphs with the run's text through the cmap in NFD, so Vietnamese copies as
  composed letters; leftovers get `/ActualText`. `lopdf` writes a classic xref; output is
  deterministic.

</details>

## Word pages (`docx_layout`)

```mermaid
flowchart LR
    R[read<br/>styles · numbering · sections<br/>notes · drawings · tables<br/>lengths → points] --> M[measure<br/>paragraph segments<br/>table cells · row fragments]
    M --> FL[flow<br/>keep-with-next · widows/orphans<br/>sections · columns]
    FL --> PL[place<br/>lines + their footnotes<br/>floats · header rows]
    PL --> PG[pages<br/>headers/footers last<br/>NUMPAGES known]
    PG --> OUT[DisplayList per page<br/>+ fragments + document map]
    FL -. dry runs for column balancing .-> FL
```

Placement is forward only, except column balancing (dry runs, then a binary search for the
shortest column height). A body with `NUMPAGES` or `SECTIONPAGES` is laid out twice. The
result is deterministic.

<details>
<summary>Stage details</summary>

- **read** opens the package once (read-only `opc::Parts`) and resolves everything that does
  not need measuring: document defaults, table styles, paragraph style chain, list levels,
  direct formatting, theme fonts and colours, table conditional parts by `w:tblLook`; list
  counters per abstract definition with restarts and legal style; sections with text
  columns; header and footer stories; footnotes and endnotes in reference order; inline and
  floating pictures and text boxes. `images` turns JPEG into PNG at most 200 dpi at the size
  shown.
- **measure** splits each paragraph at page and column breaks and lays it out with the text
  engine at the column or cell width. An inline picture is a placeholder run widened by
  letter spacing; the line then grows so the picture sits on the baseline. Beside floating
  objects a paragraph is laid out piece by piece with the indents each band leaves free.
  Nested tables are measured recursively.
- **flow** measures each block at the width of its column (cached per width) and applies
  keep with next, keep lines, widow and orphan control, page-break-before, section starts,
  page numbering and column regions.
- **place** fits lines together with the footnotes they reference (the last note may split),
  wraps lines around anchored objects and repeats table header rows.
- **pages** draws column lines, the footnote area, and headers and footers last. Every body
  paragraph piece becomes a `ParagraphFragment` and a hit region; headings become the
  document map. Objects behind text move above the page fill when a page is done.
- **Not yet:** text on both sides of a floating object, wrapping above the anchor paragraph
  or inside table cells, group shapes and VML, footnotes per column.
- **Tools:** `examples/docx_pages.rs` writes a PDF and PNGs of any `.docx`;
  `examples/docx_lines.rs` prints each page's lines as JSON for comparing with another
  renderer; `examples/doc_render.rs` does the same for a `.doc`.

</details>

## Legacy binary formats

```mermaid
flowchart LR
    B[(.xls · .doc · .ppt)] --> CFB[cfb::Compound<br/>streams]
    CFB --> DEC{encrypted?}
    DEC -- yes --> OC[offcrypto<br/>decrypt streams] --> CONV
    DEC -- no --> CONV[convert<br/>BIFF8 · Word 97 · PPT 97]
    XB[(.xlsb)] --> ZIP[zip + BIFF12<br/>record streams] --> CONV
    CONV --> TWIN[twin: in-memory<br/>xlsx · docx · pptx]
    TWIN --> VIEW[viewers · layout · agent read]
    TWIN --> ENG[OOXML engine + gate<br/>checks the edit]
    ENG --> SAVE[save<br/>re-encode only owned records]
    SAVE --> BG[binary gate<br/>gate_bin · doc · ppt · xlsb]
    BG -- ok --> OUT[(same format,<br/>re-encrypted if it was)]
    BG -- problems --> X[❌ reject]
```

The binary file is never edited blind: the edit is first checked on the OOXML twin, then the
binary that carries it is checked again: container valid, records the save does not own
byte-identical and in order, and the output converted again equals the edited twin.

| Module | Role |
|---|---|
| [`cfb`](src/cfb/mod.rs) | compound file reader, writer (balanced red-black directory) and validator; property sets |
| [`odraw`](src/odraw/mod.rs) | OfficeArt drawings shared by .xls, .doc, .ppt; raw bytes kept per record |
| [`xls`](src/xls/mod.rs) | BIFF8 ↔ xlsx twin; save checked by [`gate_bin`](src/gate_bin.rs) |
| [`doc`](src/doc/mod.rs) | Word 97 ↔ docx twin; save under `doc/save` with its own gate |
| [`ppt`](src/ppt/mod.rs) | PowerPoint 97 ↔ pptx twin; save and gate (experimental) |
| [`xlsb`](src/xlsb/mod.rs) | BIFF12 in a zip ↔ xlsx twin; save and gate (experimental) |
| [`ods`](src/ods/mod.rs) | OpenDocument → xlsx twin, read only |
| [`delimited`](src/delimited/mod.rs) | CSV/TSV: decode, grid view with text tiles, find and stats, edits saved by splicing, typed values, xlsx both ways |
| [`offcrypto`](src/offcrypto/mod.rs) | read and re-encrypt password-protected files; never adds new encryption |
| [`encrypted`](src/encrypted/mod.rs) | password-protected OOXML packages, opened to the package that the readers take, and encrypted again for a save |

<details>
<summary>cfb details</summary>

- **Reader.** `Compound::open(bytes, &Limits)` reads header, DIFAT, FAT, directory and mini
  stream into owned tables and reads stream bytes on demand. Lenient where real files are
  untidy (siblings out of name order, short chains, a short last sector), strict where data
  would be ambiguous (cycles, chains leaving the file, streams larger than the file). Cycles
  are found with Brent's algorithm; every walk is bounded by the sector count.
- **Writer.** Version 3 layout. Each storage's children are sorted by CFB name order and
  linked as a balanced tree whose incomplete last level is red, a valid red-black tree that
  strict readers accept. `Writer::copy_of` re-containers without losing streams, CLSIDs,
  state bits or times.
- **Validator.** Cross-linked, cyclic and unterminated chains, sizes against chains, header
  counts, directory links, order and colours. Out-of-order directories are a warning, since
  Excel and Word write them.

</details>

<details>
<summary>doc and ppt details</summary>

- **doc.** The FIB gives version, flags, story lengths and `fc/lcb` pairs; the piece table
  maps CPs to UTF-16 or Windows-1252 bytes, including fast-saved files; CHPX/PAPX pages and
  sprms build character, paragraph, row and section properties, toggles resolved against the
  style chain. The model keeps every story's CP range, which the save needs. Fields show
  their results; comments, revisions and notes are carried.
- **ppt.** The edit chain from `Current User` is walked newest first with a visited set,
  merging persist directories, so fast-saved files read as shown. Main masters become slide
  masters, title masters layouts; text runs carry resolved formatting so the viewer does not
  depend on pptx inheritance matching PowerPoint 97. Tables become `a:tbl` only when their
  cells tile a grid exactly. Metafiles are drawn as labelled boxes.
- **odraw.** Shapes come with merged property tables and the host's anchor and client data
  uninterpreted; `to_dml` returns `a:` fragments each host wraps. Limits: nesting 32,
  1,000,000 records, 64 MB inflated metafile.

</details>

## Places in a document (`location`, `activity`)

```mermaid
flowchart LR
    OPS[op batch] -->|intent_*| T[Targets<br/>sheet + A1 ranges<br/>docx block span<br/>slide + shapes]
    SC[gate scope] -->|applied_*| T
    T --> TS[TargetSet<br/>merge · dedupe · cap 20 × 16]
    HIT[grid hit test /<br/>display list region] --> L[Location<br/>cells · page · text span · slide/shape]
```

- `Location` is a place independent of pixels and of any host. Indexes are 0-based; text
  offsets count Unicode scalar values.
- `intent_*` map a batch to targets without reading the file, replaying its own inserts,
  deletes, renames and moves, and falling back to a coarser place when a shift needs the
  file. `applied_*` read the gate's scope, so they report what the gate allowed to change.
- The activity event wire format is in [docs/FEATURES.md](docs/FEATURES.md#activity-port-v1).

## Invariants

| # | Invariant | Enforced by |
|---|---|---|
| 1 | **Untouched parts are byte-identical**; no edit re-serialises a part it did not change | `opc::Parts::finish`, gate part counts |
| 2 | **Nothing outside the declared scope changes**; the gate is never loosened for a test | gates, scope types |
| 3 | **Every write is gated**; in-memory edit functions never write files | API shape: functions return bytes |
| 4 | **Hostile files are errors, not crashes**: no panic, unbounded allocation, file or network access driven by content | `zip_limits`, `cfb` limits, fuzz targets |
| 5 | **Strings are characters**: never split inside a code point (Vietnamese, CJK) | formula translation, text replace tests |
| 6 | **Binary formats are versioned and specified**: new bytes mean a new version, spec and golden | `tests/fixtures/*.bin` |
| 7 | **No application dependency**: no UI framework, app storage or LLM provider | `Cargo.toml` review |
| 8 | **Coordinates are explicit**: view APIs 0-based, A1 1-based, widths in characters, heights in points unless named | naming convention |

## Where tests live

| What | Where |
|---|---|
| Unit and integration tests | `#[cfg(test)]` modules next to the code: `tests.rs`, `tests_*.rs`, `*_tests.rs` |
| Synthetic fixtures | built in memory: `xlsx/view/corpus.rs`, `*/test_support.rs` (exported behind the `test-support` feature), `*/test_writer.rs` for binary formats; generated files in `tests/corpus/` |
| Golden binaries | `tests/fixtures/` |
| Fuzz | `fuzz/` targets; seeds generated by `tests/fuzz_seeds.rs` and kept current |
| Examples | `examples/`; the four integration examples run in `tests/examples_run.rs` |
| Benchmarks | `#[ignore]` tests, run with `--release -- --ignored` |
| Doc examples | rustdoc of each module, and the README (`cargo test --doc`) |

## Background

The crate was born in the AMBA desktop app. Some module docs still cite its decision records
(ADR-0xx); they are history only, and new code should explain itself without them.

| Reference | Topic |
|---|---|
| ADR-054 | Formula evaluator for cached values |
| ADR-065 | Render and layout checks for verification |
| ADR-066 | In-place xlsx patch engine |
| ADR-067 | Verification gate for office edits |
| ADR-092 | This crate and canvas viewers |
| ADR-094 | Layered stack: core, view layer, renderers, products |
