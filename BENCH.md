# Measurements

The numbers of the README, how they were taken, and those that are less flattering. They come from the public
[CI run](https://github.com/ltdangkhoa/amba-office/actions/runs/51928777241) of release 0.10.2 (commit `0a6fe898`,
2026-12-26). GitHub's machines are shared and slower than a new laptop, and they vary from run to run.

All files are synthetic, made by the bench itself. The time starts with the bytes of the file in memory: reading the
disk is not in it, and neither is drawing in the window.

## In the README

| Number | What was measured | Result | Where |
|---|---|---:|---|
| 18 ms | Workbook of 107 MB: open it and take the first 100 rows × 20 columns | 17.6 ms | Windows |
| 2 ms | The next 100 rows × 20 columns, once the sheet is read | 1.9 ms | Windows |
| 3 MB | Memory held for a sheet of 160,008 cells (20,000 rows × 8 columns) | 3.2 MB | Linux |
| 21 ms | Thumbnail, 256 px, of a Word document of 309 pages | 20.9 ms | Windows |
| 6,900+ | Tests that ran and passed: 3,383 of the crates, 3,356 of the npm packages and the sample app's page, 192 of the sample app | 6,931 | Linux; those of the crates on macOS and Windows as well |
| 3.5 million | Changed and broken inputs in 3 × 10 minutes: whole files, their XML parts, number formats | 3,515,987, no crash | Linux |

## The slower ones

| What | Result | Where |
|---|---:|---|
| Read the whole sheet of the 107 MB workbook, after the first rows are shown | 4.9 s, 346 MB at the peak | Windows |
| Change one cell of the workbook with 160,008 cells | 0.67 s | Linux, tests build |
| Check that edit: nothing else changed | 0.93 s | Linux, tests build |
| Count the pages of the Word document of 309 pages: all of it is laid out | 0.59 s | Windows |
| Draw a page in its middle | 0.32 s | Windows |

A file over the limits is refused with an error. The defaults are in
[Limits](docs/INTEGRATING.md#limits).

## Run them yourself

```bash
cargo run --release --example preview -- --bench     # times and memory, by file and call
AMBA_OFFICE_ALLOC_JSON=1 cargo test --test perf_alloc -- --nocapture     # memory of the main calls
cargo test --workspace
```

The CI job "preview bench" measures the same on every push to `main` and keeps the table with the run. It never
fails for a time: a shared machine cannot promise one. Memory has ceilings, and going over one fails the tests.
