# Contributing to amba-office

Thank you for helping. This guide covers setup, tests, the rules for test files, coding
standards, the sign-off every commit needs, and how fidelity is measured.

By taking part you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md). Report security
problems privately as described in [SECURITY.md](SECURITY.md), not in a public issue.

## Setup

1. Install Rust with [rustup](https://rustup.rs/). The crate is tested on the latest stable
   toolchain; the minimum supported version (Rust 1.89, `rust-version` in `Cargo.toml`) is
   described in [docs/POLICY.md](docs/POLICY.md).
   Add the components used below:

   ```bash
   rustup component add rustfmt clippy
   ```

2. Build and test the crate:

   ```bash
   cargo test -p amba-office            # unit and integration tests
   cargo test --workspace               # with the crates in crates/
   cargo test -p amba-office --doc      # doc examples, including the README
   cargo doc -p amba-office --no-deps --open
   ```

   A few tests need third-party templates that are not in this repository (see "Test files"). They
   skip themselves, and the rest of the suite runs.

3. Benchmarks are ignored tests. Run them in release mode, for example:

   ```bash
   cargo test --release -p amba-office tile_bench -- --ignored --nocapture
   ```

## Test files

Office files are personal data more often than not. These rules are strict:

- **Never commit real documents** from customers, employers, clients or anyone else, not even
  "anonymised" ones. Never attach them to issues or pull requests.
- **Generate fixtures in the test.** Build the workbook, document or deck in code (the tests
  use `rust_xlsxwriter` and hand-written XML for this) and keep it in memory. See
  `src/xlsx/view/corpus.rs` and the `test_support.rs` modules for helpers.
- **Committed binaries are the exception.** Only small golden files that pin a format the crate
  writes (such as `tests/fixtures/tile_v1.bin`) may be committed. Each must be regenerable by a
  test and must stay under 100 KB. Inputs larger than that are generated at test time and
  deleted afterwards.
- **Synthetic inputs** that are easier to keep than to rebuild live in `tests/corpus/` (seven
  generated workbooks, documents and decks, under 180 KB together; its README says how each
  was made).
- **Third-party templates** need a licence that allows redistribution, recorded next to the
  file. Prefer writing your own. The templates some tests use (the Velis sample deck, Common
  Paper agreements, python-docx/python-pptx samples, an mdword reference document) and one
  invented stock workbook stay in the AMBA repository's `tests/office-corpus/`: those tests
  call `host_corpus!` and skip when the directory is absent, and one line on stderr says so.
  `AMBA_OFFICE_CORPUS` points at a copy; with it set, a missing folder or file fails the test. Outside that repository this leaves out the round trips, edits and gate checks on
  those files and the eleven layout variants built on them; the variants built on the
  bundled neutral templates still run.
- Use invented names and numbers in fixtures. Vietnamese, CJK and right-to-left text are
  welcome: they catch real bugs.

When you change a binary format on purpose, regenerate its golden file (for tiles:
`AMBA_UPDATE_TILE_GOLDEN=1 cargo test -p amba-office tile`), bump the format version if
existing readers would misread the new bytes, and describe the change in the module docs and
the changelog.

## Scenarios in the running app

Unit tests do not see a click that lands on the wrong cell. For that, the sample app in
`crates/amba-office-studio` has scenarios: each opens the real app, hidden, on files it makes itself,
types and clicks in it, and compares the files on the disk. A change to one of the editors should run
the scenarios it touches:

```bash
node crates/amba-office-studio/qa/run.mjs --scenario dialogs
```

It needs a Mac or a Windows PC with somebody logged in, Node 24 and Rust. The report, with a
screenshot for each step on the Mac, goes to `crates/amba-office-studio/qa-report/`. CI does not run
the scenarios, because they need a system with a window server, so say in the pull request which ones
you ran. The list of the scenarios and the options are in the
[README of the studio](crates/amba-office-studio/README.md#tests-in-the-running-app).

## Coding standards

- **Format** with `cargo fmt`. **Lint** with `cargo clippy -p amba-office --tests` and fix
  every warning you introduce.
- **Docs alongside code.** Every new public item has rustdoc written for someone outside the
  project: what it does, the units (points, characters, 0-based or 1-based), and errors. A new
  module starts with a module doc covering its purpose, data model and an example. Binary
  formats are specified in full in their module docs. The crate is `#![deny(missing_docs)]`
  (`docx` and `layout` are exempt for now), and
  `RUSTDOCFLAGS="-D warnings" cargo doc -p amba-office --no-deps` must stay clean.
- **Preserve what you do not understand.** An edit changes only the parts and elements it
  must. Untouched zip entries are copied raw, and the gate must keep proving that.
- **No new dependencies** without discussing them in an issue first. Prefer what the crate
  already uses (`quick-xml`, `zip`, `serde`).
- **Small modules.** Split a file before it grows past roughly 800 lines.
- **Errors, not panics,** for anything that comes from a file. A malformed or hostile document
  must produce an error, never a crash or an unbounded allocation.
- Tests live next to the code in `#[cfg(test)]` modules (`tests.rs`, `tests_*.rs`), and golden
  files in `tests/fixtures/`.

## Continuous integration

CI is defined in [`.github/workflows/ci.yml`](.github/workflows/ci.yml). Every push and pull
request runs:

| Job | What it checks |
|---|---|
| `fmt` | `cargo fmt --all --check` |
| `clippy` | `cargo clippy --workspace --all-targets -- -D warnings` with default features and with `--all-features`; the root crate alone with `--no-default-features`, and the same with `--features pdf`, `--features legacy` or `--features encryption` |
| `test` | `cargo test --workspace` on Linux, macOS and Windows with default features; on Linux also the root crate with `--no-default-features --features fallback-fonts,pdf,legacy,encryption` |
| `doc` | `cargo doc --workspace --no-deps --all-features` with `RUSTDOCFLAGS=-D warnings` (allowed to fail until the documentation bar is met) |
| `wasm` | `cargo check -p amba-office-view --target wasm32-unknown-unknown` |
| `studio` | the example app: its page is packed, type-checked, tested and built, its Rust side linted and tested, with the plugin that has its files and the QA crate its scenarios use; a release build has nothing of them |
| `tauri-editor` | the sample in `examples/tauri-editor`: packs the npm packages, installs the packed files, type-checks and builds its two pages; the declaration files of both packages in an app with strict options (`vue/consumer`), with `vue-tsc` and with `tsc` |
| `msrv` | builds the crates and their tests with the toolchain named by `rust-version` |
| `deny` | `cargo-deny`: licences, advisories, bans and sources, configured in [`deny.toml`](deny.toml) |
| `semver` | `cargo-semver-checks` against the last release on crates.io (from 0.1) |
| `fuzz` | weekly and on demand: each `cargo-fuzz` target for ten minutes |

Run the same checks before you open a pull request:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test --workspace
cargo test --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
cargo deny check                      # cargo install --locked cargo-deny
cargo +1.89 check --workspace --all-features --lib --tests   # MSRV; rustup toolchain install 1.89
```

The page packages and the studio have their checks in their own folders: `npx vitest run` and the type
check in `render-ts/` and `vue/`; in `crates/amba-office-studio/`, `node scripts/pack.mjs` and then
`npm test`, `npm run check:release`.

### Licences of dependencies

`deny.toml` allows MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, Zlib and Unicode-3.0, the set
the current dependency tree needs (the file explains which crate needs which). A new
dependency under another licence needs an issue first; GPL-only and other copyleft licences are
not accepted. The bundled fonts are not crates; their licences are in
[`fonts/README.md`](fonts/README.md).

### Fuzzing

The parsers that read untrusted files are fuzzed with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (nightly Rust). The project is in
[`fuzz/`](fuzz), a separate Cargo workspace:

| Target | Input |
|---|---|
| `package` | arbitrary bytes as a package: zip reader, OPC part store, the xlsx, docx and pptx openers and inspectors, and the streaming xlsx view reader |
| `xml_parts` | the first byte picks one XML part of a small valid xlsx, docx or pptx; the rest of the input replaces that part |
| `numfmt` | an 8-byte `f64`, a flag byte, then a number-format code, formatted in every locale |
| `delimited` | two bytes that choose how, then a CSV or TSV file: shown, one cell written, rows and columns inserted and deleted; the other cells must stay |
| `encrypted` | a password-protected package, the header of one, or its content |

```bash
cargo install cargo-fuzz
mkdir -p fuzz/corpus/package
cargo +nightly fuzz run package fuzz/corpus/package fuzz/seeds/package -- -max_total_time=300
```

The harness code is in `fuzz/src/lib.rs`. `tests/fuzz_seeds.rs` runs every harness over the
committed seed corpus (`fuzz/seeds/`, generated, under 50 KB) on stable, so `cargo test`
catches a harness that no longer compiles or a seed that panics. After changing a skeleton
package or a seed list, regenerate the seeds:

```bash
AMBA_FUZZ_WRITE_SEEDS=1 cargo test --test fuzz_seeds
```

A crash found by fuzzing is a security bug if a crafted file triggers it: report it as
described in [SECURITY.md](SECURITY.md), then add the minimised input as a regression test
built in code.

## Developer Certificate of Origin

Contributions are accepted under the [Developer Certificate of Origin 1.1](https://developercertificate.org/)
(DCO). There is no CLA. The DCO is a statement that you wrote the change, or otherwise have the
right to submit it under the project's licence (MIT OR Apache-2.0).

You certify it by adding a `Signed-off-by:` line with your real name and email to every commit:

```text
Signed-off-by: Your Name <the email in your git config>
```

Git adds it for you:

```bash
git commit -s -m "fix(numfmt): round half away from zero in fractions"
```

Forgot it? Amend the last commit with `git commit --amend -s --no-edit`, or sign every commit
of your branch with `git rebase --signoff main`, then force-push the branch.

## Pull requests

Before you open a pull request, check that:

- [ ] every commit is signed off (`git commit -s`);
- [ ] the checks in [Continuous integration](#continuous-integration) pass locally (at least
      `cargo fmt --check`, both Clippy runs with `-D warnings` and `cargo test`);
- [ ] new behaviour has tests with generated fixtures, and no real documents were added;
- [ ] public items and modules you added or changed have rustdoc;
- [ ] user-visible changes are listed under `[Unreleased]` in [CHANGELOG.md](CHANGELOG.md);
- [ ] breaking API changes are called out in the description.

Keep pull requests focused: one fix or feature each. Commit messages follow
[Conventional Commits](https://www.conventionalcommits.org/) (`feat(xlsx): …`, `fix(numfmt): …`,
`docs: …`).

Maintainers: how a change gets in and how a version gets out is described in
[docs/MAINTAINING.md](docs/MAINTAINING.md).

## How fidelity is measured

"Looks right" is not a test. Today the crate measures fidelity in four ways:

1. **Edit fidelity.** After every edit the gate compares the output with the original: the
   number of byte-identical parts, the parts that changed, and a semantic diff that must match
   the declared edits exactly. Tests assert on these numbers.
2. **Formatting tables.** Number formats are tested as a table of format code × value ×
   locale → expected text, using Excel's documented output (and LibreOffice's where Excel is
   ambiguous).
3. **Golden binaries.** Formats the crate emits, such as tile v1, are pinned by golden files
   that a second, independent decoder also reads.

4. **Render harness** (run by the maintainers, not in this repository).
   `examples/fidelity_corpus.rs` (feature `test-support`) writes one small synthetic workbook
   per feature (number formats en-US and vi-VN, fonts, fills, borders, alignment and wrap,
   merges, frozen panes, `cellIs` conditional formats, sizes, hidden rows and columns,
   Vietnamese text, overflow, gridlines) with a fixed page setup, plus the tiles and sheet
   layout the canvas grid reads. The reference is an open-source office suite's `x2t` converter (xlsx → PDF,
   print layout, locale passed as `m_nLcid`); a calibration copy with printed gridlines gives
   the reference's row and column edges. The canvas grid renders the same tiles in Chrome.
   Each merge and visible cell is compared as a region (fill colour, ink colour, ink overlap
   with a small shift tolerance), and the engine's display text is compared with the PDF
   text per cell. The output is a Markdown report with side-by-side images and a JSON
   summary. It is skipped when `x2t` is not installed and is not yet a release gate:
   once a baseline is agreed, a release will not be allowed to lower any feature's score.
   LibreOffice may become a second reference for CI.

5. **Text calibration** (`pnpm run fidelity:text`, `scripts/office-fidelity/text-calibration.mjs`).
   `examples/text_calibration.rs` writes docx paragraphs in Calibri, Cambria, Arial, Times
   New Roman and Courier New (several sizes and widths, English and Vietnamese, left and
   justified) and the lines `text` lays out for them with the bundled Carlito, Caladea and
   Liberation. The reference `x2t` renders them with the Office fonts it finds on the machine, converts the docx to PDF and
   pdf.js reads its lines: the report gives the share of identical line breaks and the line
   width error. Skipped without `x2t`.
