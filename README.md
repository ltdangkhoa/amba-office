# amba-office

[![crates.io](https://img.shields.io/crates/v/amba-office.svg)](https://crates.io/crates/amba-office)
[![docs.rs](https://img.shields.io/docsrs/amba-office)](https://docs.rs/amba-office)
[![CI](https://github.com/ltdangkhoa/amba-office/actions/workflows/ci.yml/badge.svg)](https://github.com/ltdangkhoa/amba-office/actions/workflows/ci.yml)
![license](https://img.shields.io/crates/l/amba-office.svg)

**Edit Office files someone else made, and prove nothing else changed.**
A Rust core for xlsx, docx and pptx (plus legacy xls, doc, ppt): in-place edits behind a
verification gate, Excel-accurate viewing, and rendering to PNG, canvas and PDF.

> **0.1, API not yet stable.** A minor release may break the API before 1.0
> ([docs/POLICY.md](docs/POLICY.md)).

## At a glance

```mermaid
flowchart LR
    subgraph IN[Files]
        direction TB
        X[xlsx · xlsm]
        D[docx]
        P[pptx]
        L[xls · doc · ppt<br/>xlsb · ods]
    end

    subgraph CORE[amba-office]
        direction TB
        E[✏️ Edit<br/>op batch → bytes]
        G[🛡️ Gate<br/>verify vs scope]
        V[👁️ View<br/>stream · style · format]
        R[🖨️ Render<br/>text · pages · slides]
    end

    subgraph OUT[Outputs]
        direction TB
        S[💾 same format, saved]
        T[🧩 tiles for a canvas grid]
        PNG[🖼️ PNG]
        AM[🎨 AMBD display list]
        PDF[📄 PDF with real text]
    end

    IN --> E --> G --> S
    IN --> V --> T
    IN --> R --> PNG & AM & PDF
```

## The core idea: edit → gate → save

```mermaid
sequenceDiagram
    autonumber
    participant App as Your app
    participant Eng as Engine (xlsx/docx/pptx)
    participant Gate as Gate
    App->>Eng: original bytes + JSON op batch
    Note over Eng: parse only the parts the ops touch,<br/>copy every other zip entry raw
    Eng-->>App: new bytes + scope (what it declared)
    App->>Gate: original, new bytes, scope
    Note over Gate: opens? well-formed? consistent?<br/>any change outside the scope?
    alt report.ok
        Gate-->>App: ✅ write the file
    else problems
        Gate-->>App: ❌ reject, original untouched
    end
```

| | Rule |
|---|---|
| 🧱 | **Untouched parts stay byte-identical**: charts, pivots, custom XML, extensions |
| 📋 | **Every change is declared** in a scope; the gate rejects anything else |
| ✍️ | **Tracked changes** in docx: "accept all" must equal the untracked edit |
| 🧯 | **Hostile files are errors, not crashes**: size limits on every zip and compound file |

## Formats

| Format | Read | Edit + gate | Save back | Render | Stability |
|---|:-:|:-:|:-:|:-:|---|
| **xlsx** · xlsm | ✅ | ✅ | ✅ | ✅ print to PDF | stable · PDF preview |
| **docx** | ✅ | ✅ tracked or not | ✅ | 🚧 pages | stable · layout experimental |
| **pptx** | ✅ | ✅ incl. charts | ✅ | 🚧 slides | stable · layout experimental |
| xls (BIFF8) | ✅ | ✅ | ✅ as xls | via xlsx | preview |
| doc (Word 97) | ✅ | ✅ | ✅ as doc | via docx | preview |
| ppt | ✅ | 🚧 | 🚧 as ppt | via pptx | experimental |
| xlsb | ✅ | 🚧 | 🚧 as xlsb | via xlsx | experimental |
| ods | ✅ | — | — | via xlsx | experimental, read only |
| Markdown · text | ✅ | — | → docx | ✅ PDF | preview |

✅ works and is tested · 🚧 partial · — not supported.
Every row, with the module and the tests behind it: [docs/FEATURES.md](docs/FEATURES.md).

## Where it fits

| Crate | Best at | Not built for |
|---|---|---|
| [`calamine`](https://crates.io/crates/calamine) | fast reading of values and formulas | writing |
| [`rust_xlsxwriter`](https://crates.io/crates/rust_xlsxwriter) | writing new, richly formatted xlsx | changing an existing file |
| [`umya-spreadsheet`](https://crates.io/crates/umya-spreadsheet) | read, modify, write through a full object model | keeping parts outside its model byte for byte |
| **amba-office** | small, verified edits to existing xlsx/docx/pptx; viewers that look like Office | bulk data extraction (use `calamine`) |

This is our reading of those projects' docs; corrections are welcome.

## Quick start

```toml
[dependencies]
amba-office = "0.8"   # features: bundled-fonts, fallback-fonts, pdf, legacy (all default)
serde_json = "1"      # op batches are JSON values
```

### Edit cells and verify

```rust,no_run
use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::ops::parse_ops;
use serde_json::json;

fn main() -> Result<(), String> {
    let input = std::fs::read("book.xlsx").map_err(|e| e.to_string())?;
    let ops = parse_ops(&json!([
        { "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "B2", "value": 12 },
            { "ref": "D10", "formula": "=SUM(D2:D5)" }
        ] }
    ]))?;

    // Apply in memory; cached formula values are recalculated.
    let edited = edit_xlsx_bytes(&input, &ops)?;

    // Reject anything outside the declared scope before writing.
    let report = verify_xlsx_edit(&input, &edited.bytes, &edited.scope);
    if !report.ok {
        return Err(report.problems.join("\n"));
    }
    println!("{} of {} parts byte-identical", report.parts_identical, report.parts_total);
    std::fs::write("book.xlsx", &edited.bytes).map_err(|e| e.to_string())
}
```

### Format a number the way Excel shows it

```rust
use amba_office::numfmt::{format, FormatOptions, Locale, Value};

let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
assert_eq!(format(Value::Number(1234.5), "#,##0.00", &vi).text, "1.234,50");
assert_eq!(format(Value::Number(46000.0), "dd/mm/yyyy", &vi).text, "09/12/2025");
```

<details>
<summary><b>Read a window of a sheet with its styles</b></summary>

```rust,no_run
use amba_office::numfmt::Locale;
use amba_office::xlsx::paint::paint_cell;
use amba_office::xlsx::view::ViewWorkbook;

fn main() -> Result<(), String> {
    let book = ViewWorkbook::open("report.xlsx")?;
    let sheet = book.sheet_at(0)?; // parsed lazily, then cached
    let styles = book.style_table(Locale::ViVn)?;

    let tile = sheet.tile(0..50, 0..10); // rows 0..50, columns 0..10, 0-based
    for cell in &tile.cells {
        let painted = paint_cell(&styles, &sheet, cell);
        if let Some(f) = &painted.formatted {
            println!("({}, {}) {:?} bold={}", cell.row, cell.col, f.text, painted.style.font.bold);
        }
    }
    Ok(())
}
```

</details>

<details>
<summary><b>Encode a tile for a canvas viewer</b></summary>

```rust,no_run
use amba_office::numfmt::Locale;
use amba_office::xlsx::tile_codec::{decode_tile, encode_tile};
use amba_office::xlsx::view::ViewWorkbook;

fn main() -> Result<(), String> {
    let book = ViewWorkbook::open("report.xlsx")?;
    let sheet = book.sheet_at(0)?;
    let styles = book.style_table(Locale::EnUs)?;

    let bytes = encode_tile(&sheet, &styles, 0, 0..200, 0..30);
    let tile = decode_tile(&bytes)?; // viewers decode the same bytes in JavaScript
    println!("{} cells, {} styles, {} bytes", tile.cells.len(), tile.styles.len(), bytes.len());
    Ok(())
}
```

</details>

<details>
<summary><b>Lower the zip limits for untrusted input</b></summary>

```rust,no_run
use amba_office::docx::Document;
use amba_office::zip_limits::Limits;

let limits = Limits::default()
    .with_max_part_bytes(32 << 20)
    .with_max_total_bytes(128 << 20);
let doc = Document::open_with_limits(std::fs::read("in.docx").unwrap(), &limits);
```

</details>

### Preview a file (thumbnail, PDF)

```rust,no_run
use amba_office::preview::{Document, Limits};

let bytes = std::fs::read("deck.pptx").unwrap();
let limits = Limits::default().with_timeout(std::time::Duration::from_secs(2));
let mut doc = Document::open(&bytes, Some("deck.pptx"), &limits).unwrap();
let thumb = doc.thumbnail(256).unwrap(); // RGBA, long side <= 256, Embedded or Rendered
let pdf = doc.to_pdf(Some(0..10)).unwrap(); // feature `pdf`
```

Bytes in, pixels out: no paths, threads or panics; see
[docs/INTEGRATING.md](docs/INTEGRATING.md#preview-in-a-file-browser).

The snippets above are compiled as doc tests; the number-format one also runs.

### Runnable examples

| Example | Shows |
|---|---|
| [`edit_xlsx`](examples/edit_xlsx.rs) | set cells and a formula → gate → save → read back |
| [`docx_tracked_edit`](examples/docx_tracked_edit.rs) | a tracked paragraph insert, with an author |
| [`to_pdf`](examples/to_pdf.rs) | docx or pptx → PDF |
| [`legacy_roundtrip`](examples/legacy_roundtrip.rs) | edit an `.xls` or `.doc`, save it back as binary |
| [`preview`](examples/preview/main.rs) | thumbnail, page count and PDF of a file with timings; `--bench` ([BENCH.md](BENCH.md)) |

Run one with `cargo run --example edit_xlsx`. The full guide (errors, limits, features,
stability) is [docs/INTEGRATING.md](docs/INTEGRATING.md).

## Architecture

```mermaid
flowchart TB
    subgraph L4[Entry points]
        ED[edit · edit_docx · edit_pptx]
        GT[gate · gate_docx · gate_pptx · gate_bin]
        VW[xlsx::view · tile_codec]
        LY[docx_layout · pptx_layout<br/>xlsx::print · markdown]
    end
    subgraph L3[Format engines]
        XE[xlsx::Workbook<br/>+ recalc]
        DE[docx::Document]
        PE[pptx::Deck]
    end
    subgraph L2[Shared building blocks]
        ST[style_table · numfmt · color]
        TX[text engine]
        DL[display list<br/>PNG · AMBD · PDF]
    end
    subgraph L1[Containers]
        OPC[opc::Parts<br/>zip, raw copy]
        BR[xls · doc · ppt · xlsb · ods<br/>bridges]
        CFB[cfb<br/>compound files]
    end

    ED --> XE & DE & PE
    GT --> XE & DE & PE
    VW --> ST
    LY --> ST & TX
    TX --> DL
    XE & DE & PE --> OPC
    BR --> CFB
    BR -. in-memory OOXML .-> OPC
```

Legacy binary files are bridged into an in-memory OOXML package, go through the same engines
and gates, and are written back in their own format. Module-by-module design, invariants and
where tests live: [ARCHITECTURE.md](ARCHITECTURE.md).

## Limits

| Check (every zip package) | Default |
|---|---|
| Entries | 10,000 |
| One entry, uncompressed | 256 MB |
| Whole package, uncompressed | 1 GB |
| Compression ratio, entries over 1 MB | 200 : 1 |

Sizes are counted while inflating, so a header that understates a size does not help. Over a
limit, the error starts with `package_too_large`. `open_with_limits` and
`from_bytes_with_limits` take your own limits.

## Roadmap

```mermaid
timeline
    0.1–0.5 : standalone repository, crates.io
            : typed errors, edit-op JSON schema
            : CI on Linux, macOS, Windows
    0.6 : page viewer (preview API, AMBD display lists)
        : amba-office-render, a TypeScript canvas viewer
    0.7 : read-only spreadsheet grid viewer
        : fast first tile, per-sheet caches, prefetch
        : charts, pictures and shapes on the grid
    0.8 : Excel's Insert / Delete Cells with shift
        : Excel parity of list validation
        : headless editing building blocks in amba-office-render
        : first npm releases of amba-office-render and amba-office-vue
    Next : xls and doc to stable
         : ppt and xlsb edit and save
         : docx and pptx layout fidelity
```

Changes: [CHANGELOG.md](CHANGELOG.md) · versioning and MSRV: [docs/POLICY.md](docs/POLICY.md).

## Contributing

Bug reports with a **small, synthetic** file help most; never attach real documents from
customers or employers. See [CONTRIBUTING.md](CONTRIBUTING.md) (DCO sign-off), the
[Code of Conduct](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md) for private reports.

## License

MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
Bundled fonts keep their SIL OFL 1.1 licence: Noto Sans and Fira Mono, and with the default
`bundled-fonts` feature Carlito, Caladea and Liberation (see [fonts/README.md](fonts/README.md)
for the Reserved Font Names and the Caladea notice). `default-features = false` leaves them out
(the `fallback-fonts` feature brings Noto Sans and Fira Mono back).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
