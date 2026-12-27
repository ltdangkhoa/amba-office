# Measurements

The numbers of the README, how they were taken, and those that are less flattering. They come from the public
[CI runs](https://github.com/ltdangkhoa/amba-office/actions/workflows/ci.yml?query=branch%3Aline-0.11) of the branch of
release 0.11.0: memory, tests and inputs from [the last one](https://github.com/ltdangkhoa/amba-office/actions/runs/52026977528)
(commit `bb4430c`, 2026-12-27), and the times on Windows from the last eight. GitHub's machines are shared and slower than a
new laptop, and one can be twice as fast as another. So a time on Windows is the middle one of the eight runs, with the
fastest and the slowest beside it. The README of 0.10.2 had the times of a single run, on a fast machine.

All files are synthetic, made by the bench itself. The time starts with the bytes of the file in memory: reading the
disk is not in it, and neither is drawing in the window.

## In the README

| Number | What was measured | Result | Where |
|---|---|---:|---|
| 27 ms | Workbook of 107 MB: open it and take the first 100 rows × 20 columns | 27.4 ms (17.2 to 59.9) | Windows |
| 2 ms | The next 100 rows × 20 columns, once the sheet is read | 1.8 ms (1.4 to 2.1) | Windows |
| 3 MB | Memory held for a sheet of 160,008 cells (20,000 rows × 8 columns) | 3.2 MB | Linux |
| 33 ms | Thumbnail, 256 px, of a Word document of 309 pages | 32.6 ms (27.6 to 41.6) | Windows |
| 7,200+ | Tests that ran and passed: 3,539 of the crates, 3,548 of the npm packages and the sample app's page, 202 of the sample app | 7,289 | Linux; those of the crates on macOS and Windows as well |
| 3.5 million | Changed and broken inputs in 3 × 10 minutes: whole files, their XML parts, number formats | 3,544,801, no crash | Linux |

## The slower ones

| What | Result | Where |
|---|---:|---|
| Read the whole sheet of the 107 MB workbook, after the first rows are shown | 7.3 s (5.0 to 10.0), 346 MB at the peak | Windows |
| Change one cell of the workbook with 160,008 cells | 0.68 s | Linux, tests build |
| Check that edit: nothing else changed | 0.94 s | Linux, tests build |
| Count the pages of the Word document of 309 pages: all of it is laid out | 0.83 s (0.53 to 1.01) | Windows |
| Draw a page in its middle | 0.44 s (0.29 to 0.53) | Windows |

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
