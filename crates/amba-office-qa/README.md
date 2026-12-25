# amba-office-qa

A QA harness for Tauri apps that embed the amba-office editors. It drives the real app from
inside its own page: DOM events in, the app's own commands and files on disk to check against, a
screenshot per step. It is never released as a package. The app it tests here is the studio, in
`crates/amba-office-studio`: its README has the command that runs a scenario.

| Folder | What |
|---|---|
| `web/` | the page side, TypeScript source: step recorder, DOM and grid driving, perf measuring, and the scenarios that run in every app (`web/scenarios/`) |
| `src/` | the host side, a Rust crate: the shared `qa_*` commands, the window guard, screenshots, timings and the fixtures the scenarios work on |
| `runner/` | the node side: builds and starts the app with its own Vite server and a scratch home, collects the report |

Nothing here may reach a release build. The page side is injected by a Vite dev server only. The
crate is empty without debug assertions (`#![cfg(debug_assertions)]`), and every use of it in an app
sits right under an attribute with `debug_assertions`; the studio's `scripts/check-release.mjs` checks
both.

## Using it in an app

1. **Adapter.** Implement `QaHost` (`web/host.ts`): when the app is ready, how a file is opened and
   closed the way a person does, the commands that read a sheet, and the accepted wordings of a
   text key. `qa_*` commands are not part of it: they have the same names in every app. Steps of
   shared scenarios that the app cannot do are named in `differences`, each with the reason: the
   report shows them as skipped. The members about documents and decks (`openControl`,
   `pickPicture`, `slideLayout`, `chartData`, `slideFormat`, `pdfInfo`) and about a file header
   (`openFileMenu`, `closeFileMenu`) may be left out, and so may `resolveReference`, for an app
   without written references to cells. An app that shows the zoom picker in its format bar says so
   with `zoomInBar`. A scenario calls `willSave` before each click that makes a new file: an app with a
   save dialog queues the answer there. A few
   scenarios are made by a function that takes steps or commands only one app has, such as
   `comments(appSteps)`.
2. **Entry.** One module calls `startQa(host, scenarios)`; the QA Vite server injects it into the
   page after the app's own module. Inject a module that imports `listenerProbe` before the app's
   module, or the scroll scenario cannot see the app's listeners.
3. **Alias.** `amba-office-qa/<name>` must resolve to `web/<name>.ts` everywhere, so there is one
   copy of each module: the adapter is kept in one of them.
4. **Runner.** A script calls `runQa(app, argv)` with the app's parameters (`QaApp` in
   `runner/run.mjs`): root, manifest, binary, build folder, report folder, forbidden
   ports, and what to do before a build and before a run. `summaryCli` in `runner/summary.mjs` prints a report again.

5. **Host side.** Register the commands of `amba_office_qa::commands` and `::perf`. Call
   `override_dev_url` on the Tauri context, `window::before_run` before the app runs, and
   `window::builder` and `window::after_build` around the main window. Write four commands of the
   app's own: `qa_fixture` (`fixtures::write` plus the app's kinds, then
   `fixtures::write_reference`), `qa_finish` (what the app must release, then `finish`),
   `qa_memory` (`perf::core_memory` plus the app's caches) and `qa_zip_part`
   (`package::part_text` with the app's reader of `.xls` and `.xlsb` files).

   Three more commands read back a file that a scenario wrote. `qa_office_check` is
   `office_check::check` with the app's own verifier: its problems, and the format and lines of the
   cells asked for. `qa_xlsx_readers` and `qa_xlsb_readers` are `readers::read_xlsx` and
   `readers::read_xlsb`: the cells as readers other than the editor's own see them. One is a
   library; the other is a converter on the machine whose path the app gives, or the reason why
   there is none.

The app must offer the editors' dev hooks (`__ambaCanvasGrids`, `__ambaGridPerf`,
`__ambaWordViewers` and `__ambaSlideViewers` with their `probe`) and test ids. `office-mem` also
reads `__ambaMemStats`, the app's counters of what the page still holds.
The grid's perf hook reports a file's `path` as the `rel` that `openFile` got.

## Fixtures

`projectWith(h, name, [[kind, rel, steps?], …])` makes synthetic files through `qa_fixture`.

**No fixture name may be a part of another one in the same project.** A host may find a file by a
part of its name, so `Tab.csv` could open `DataTab.csv`.

## Runner options

| Option | What |
|---|---|
| `--scenario <name>` | the scenario; the app has a default |
| `--steps <id,id>` | run only these steps |
| `--no-build`, `--profile debug\|perf` | reuse the built binary; which build |
| `--bin`, `--app-root`, `--manifest` | win over the app's own binary, root and Cargo manifest |
| `--port <n>`, `--timeout <s>` | the QA Vite server's port (1441); the run's limit: 600, or what `runner/limits.json` gives the scenario |
| `--env KEY=VALUE` | one more variable on the app process; an empty value removes it. `QA_BUDGETS=report` notes speed limits that are passed and fails no step for them |
| `--save-idle <ms>`, `--verify-layout` | Word measuring and checking |
| `--keep` | keep the scratch folder |

A run that reaches its limit is stopped. Its summary says `stopped after N s`, and its report has
`stoppedAfter`: that is no result, neither passed nor failed.

Exit code: 0 when no step failed, 1 when one did or the run was cut short, 2 when it could not
start.

### Choosing steps

A step that is not chosen does not run and takes no screenshot. It is listed under `filtered` in
the report and counted at the end of the summary's first line, never as passed. Screenshot names
stay those of a full run. An id that never came up fails the run (`unknown step ids: …`).

Steps build on each other: choose the one that opens the file too. A fixture that names its steps
is made only when one of them is chosen; a fixture without a list is always made.

### Ending the app on purpose

A scenario that needs a crash calls `allowRelaunch(h)` and then makes the app exit with code 86. The
runner starts it once more with the same scratch folder, and the scenario runs again with
`h.config.phase === 2`. The report holds the steps of both phases, and the time limit covers both.
Code 86 without `allowRelaunch`, or a second time, fails the run.
