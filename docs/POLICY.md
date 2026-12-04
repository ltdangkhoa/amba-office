# Versioning, MSRV and deprecation policy

## Semantic versioning

`amba-office` follows [Semantic Versioning 2.0](https://semver.org/spec/v2.0.0.html) as Cargo
interprets it.

**Before 1.0** (where the crate is now):

- A **minor** bump (`0.x` → `0.(x+1)`) may contain breaking changes to the public API, to the
  op batch JSON vocabulary, or to binary formats.
- A **patch** bump (`0.x.y` → `0.x.(y+1)`) never breaks: bug fixes, new items, new op fields
  with defaults, documentation.
- Breaking changes are listed under a **Breaking** heading in [CHANGELOG.md](../CHANGELOG.md),
  with migration notes.
- From 0.1, CI runs `cargo-semver-checks` (the `semver` job, switched on by the repository
  variable `SEMVER_CHECKS=true` after the first real release) so that an accidental break in a
  patch release fails the build.

**From 1.0:** only a major bump breaks the public API.

What counts as public API:

- every `pub` item reachable from the crate root, except items marked `#[doc(hidden)]` and the
  helpers behind the `test-support` feature;
- the JSON op vocabulary accepted by the `ops` modules;
- binary formats such as the tile format. These carry their own version number in the bytes:
  a reader rejects versions it does not know, and a format change that old readers would
  misread always gets a new version, independently of the crate version.

What does not count: the exact text of error messages, `Debug` output, rendering differences
that move closer to Excel, Word or PowerPoint, and performance.

## Minimum supported Rust version (MSRV)

**Current MSRV: Rust 1.89** (`rust-version = "1.89"` in `Cargo.toml`).

Why 1.89: the dependency tree sets the floor. The locked `zip` 9.9 and `calamine` 0.39 declare
`rust-version = "1.89"` (the patched releases of both; see the CHANGELOG); `lopdf` 0.47 and
`time` ask for 1.88, and the rest for 1.85 or less. The crate itself uses the 2021 edition and nothing newer than the dependencies need:
with `rust-version` set, Clippy's `incompatible_msrv` lint checks every standard-library API
the crate calls against the MSRV. The `msrv` job in CI builds the crate and its
tests with exactly that toolchain from the committed `Cargo.lock`. (Until the standalone
repository runs that job, 1.89 is derived from metadata and Clippy, not yet from a build on a
1.89 toolchain.)

**Policy (proposed): the latest stable Rust release minus 2.** With a new stable release every
six weeks, that gives users about three months to upgrade. The actual MSRV may stay lower
than that window when the dependencies allow it; it is never raised without a reason.

- Raising the MSRV within this window is **not** a breaking change and may happen in a minor
  release (also after 1.0). It is always noted in the changelog.
- A dependency update that needs a newer toolchain fails the `msrv` job. It is then either
  held back, or the MSRV is raised in the same change and the changelog says so.
- The crate uses the 2021 edition.

## Deprecation

- An item to be removed is first marked `#[deprecated(since = "0.x.y", note = "use … instead")]`
  and kept for **at least one minor release** before removal (from 1.0: until the next major
  release).
- Op names and fields in the JSON vocabulary are deprecated the same way: the old spelling is
  still accepted, documented as deprecated, and removed no earlier than the next minor release.
- Every deprecation and removal is listed in the changelog with the replacement.
- Binary format versions: a reader keeps decoding the previous format version for at least one
  minor release after a new version becomes the default writer output.
