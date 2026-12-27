# Maintaining amba-office

This page is for the maintainers: what is in this repository, how a change gets in, and how a version
gets out. For contributors there is [CONTRIBUTING.md](../CONTRIBUTING.md); what a version number
promises is in [POLICY.md](POLICY.md).

**This repository is the source.** Every change is made here. Apps, the maintainers' own included, use
the published crates and packages with exact versions, and hold no copy of the code.

## What is where

| Folder | What | Released as |
|---|---|---|
| the root | the engine: read, edit, save, lay out | crate `amba-office` |
| `crates/amba-office-view/` | the caret in a page of text | crate `amba-office-view` |
| `crates/amba-office-session/` | open files, locks, safe writes, undo | crate `amba-office-session` |
| `render-ts/` | canvas viewers and the parts of a grid without a framework | npm `amba-office-render` |
| `vue/` | the sheet, Word and slide editors, and their parts | npm `amba-office-vue` |
| `crates/tauri-plugin-amba-office/` | the files of an app on Tauri 2: commands, undo copies, the watch for outside changes | crate `tauri-plugin-amba-office`, [by hand](#the-tauri-plugin) for now |
| `crates/amba-office-studio/` | an example app | never |

The root is a workspace with the crates in `crates/`. The studio is a workspace of its own, with a
second `Cargo.lock` in its `src-tauri/`; the plugin belongs to it, so that the tests of the engine do not
build Tauri.

## The normal cycle

1. A branch and a pull request, also for the maintainers. A fix comes with a test that fails without it.
2. Lines under `[Unreleased]` in the changelog of each crate or package that changed: `CHANGELOG.md`
   in the root, in `crates/*/`, in `render-ts/` and in `vue/`.
3. All jobs of the CI are green. Then merge.

A test that is red on one system only shows a fault on that system. Mend the fault. Do not loosen the
test, and do not leave it out for that system, unless what it asks for does not exist there.

## What the CI does not test

- **Third-party files.** Some tests of the engine need templates that may not be passed on here. In the
  CI they are skipped, and a line in the log says so. The maintainers have the files and run, before
  each release of the engine:

  ```bash
  AMBA_OFFICE_CORPUS=/absolute/path/to/the/folder cargo test --workspace --locked
  ```

  With the variable set nothing is skipped: a folder or file that is not there is an error.
- **A running app.** No job opens a window. Start the studio (its
  [README](../crates/amba-office-studio/README.md) says how) and open, change, save and undo one
  spreadsheet, one Word document and one slide deck, on macOS and on Windows.

## A release

1. **Versions.** Before 1.0 a change that can break a user's code raises the minor version. A crate or
   package without changes keeps its version. The places:

   | Version of | Also in |
   |---|---|
   | `amba-office` | `crates/amba-office-session/Cargo.toml`, `crates/tauri-plugin-amba-office/Cargo.toml`, the studio's `src-tauri/Cargo.toml`, `README.md`, `docs/INTEGRATING.md`, the pairing lines in the READMEs of `render-ts/` and `vue/` |
   | `amba-office-view` | `crates/amba-office-session/Cargo.toml` |
   | `amba-office-session` | `crates/tauri-plugin-amba-office/Cargo.toml`, the studio's `src-tauri/Cargo.toml`, `docs/INTEGRATING.md` |
   | `tauri-plugin-amba-office` | the studio's `src-tauri/Cargo.toml`, `examples/tauri-editor/src-tauri/Cargo.toml`, the pairing lines in `README.md`, its own README, `vue/README.md` and `vue/docs/TAURI.md` |
   | `amba-office-render` | its `package-lock.json`, `RENDER_VERSION` in `render-ts/src/grid/formatVersion.ts`, `peerDependencies` in `vue/package.json` |
   | `amba-office-vue` | its `package-lock.json` |

   Then renew the three `Cargo.lock` files (root, studio, `examples/tauri-editor/src-tauri`) with a `cargo check`, and the
   `package-lock.json` of `examples/tauri-editor` as its README says. A new minor version of `amba-office` means
   one of `amba-office-session` too, since its API has types of the engine in it.
2. **Changelogs.** `[Unreleased]` becomes the version and the date.
3. **Tests.** The CI is green on that commit, and the two checks above were made on it.
4. **To `main`.** Start the CI on the branch by hand (Actions, CI, "Run workflow"); once it is green for
   that very commit, take `main` forward to it without a merge commit.
5. **Pack and look.** Actions, Release, "Run workflow" on `main`, without *Publish*: the summary has the files
   with their checksums and the text of the release. crates.io has a size limit, and the fonts are most
   of `amba-office`. The same on your machine, in a clean checkout: `.github/scripts/release.sh pack <empty folder>`.
6. **Publish.** The same with *Publish*. The run packs, waits for the approval of a maintainer, publishes what is not out
   yet in the order the packages need, compares what the registries serve with the packed files, tags the
   commit and makes the GitHub release from the changelogs. If it stops in between, run the failed jobs
   again: nothing is published twice. The tag is `v` and the version of `amba-office`; if only another part is
   released, it has its name: `amba-office-vue-v0.3.1`.

### What the release workflow needs, once

No token is stored anywhere: the registries trust `.github/workflows/release.yml`.

- On GitHub: Settings, Environments, `release`, with *Required reviewers* and *Deployment branches*: only `main`.
- On crates.io, for each crate: Settings, Trusted Publishing, GitHub: the owner and the name of the repository, the
  workflow `release.yml`, the environment `release`. A new crate is published by hand the first time.
- On npm, for each package: Settings, Trusted publishing, GitHub Actions: the same four, and *npm publish* among the
  allowed actions. npm drops an entry that is not used within two days, so make it on the day of the first
  release.

### The Tauri plugin

`tauri-plugin-amba-office` is not in the release workflow yet: crates.io can only trust a workflow for a crate that exists.
Its first version is published by hand, right after the release of the other packages, since it needs `amba-office` and
`amba-office-session` on crates.io. In a clean checkout of the release's tag:

```bash
cargo publish --locked --dry-run --manifest-path crates/tauri-plugin-amba-office/Cargo.toml
cargo login    # with a token made for this: it may publish new crates and expires soon
cargo publish --locked --manifest-path crates/tauri-plugin-amba-office/Cargo.toml
cargo logout
```

`--dry-run` compiles the packed crate and uploads nothing. Then delete the token on crates.io, and set up Trusted
Publishing for the crate as [above](#what-the-release-workflow-needs-once).

For the second version, add the crate to the list in `.github/scripts/release.sh`:

```bash
PACKAGES="amba-office amba-office-view amba-office-session tauri-plugin-amba-office amba-office-render amba-office-vue"
```

The line alone is not enough. The plugin belongs to the workspace of the studio, so `cargo package` and `cargo publish` in
`pack` and `publish` find it only with `--manifest-path crates/tauri-plugin-amba-office/Cargo.toml`, in a call of its own. And it
cannot be packed before the versions of the engine and the session that it asks for are on crates.io: when those are new too,
release the plugin in a second run.

A published version cannot be replaced. `cargo yank` and `npm deprecate` keep new users off a bad one;
the way out is the next version.

### Pre-releases

An app that needs a fix before the next version gets a pre-release: `0.10.1-alpha.1`, on npm with
`npm publish --tag next`, so that nobody gets it without asking for it. The steps are those of a
release; step 3 may be the CI alone. Leave out no crate that the pre-release needs: a pre-release of
`amba-office` is not used by an `amba-office-session` that asks for the last release.

## A security fix

Reports come in through GitHub's private vulnerability reporting (see [SECURITY.md](../SECURITY.md)),
and the discussion stays there.

1. Make the fix in the private fork of the draft advisory. The CI does not run there, so run the tests
   by hand.
2. Until the release nothing about it appears in this repository: no branch, no issue, no changelog
   line, no telling test name.
3. Merge, release a patch version at once, then publish the advisory with the fixed version.
4. Tell the apps whose maintainers you know that there is a version to take. Do not say more than the
   advisory does before it is out.
