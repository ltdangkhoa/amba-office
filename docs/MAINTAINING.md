# Maintaining amba-office

This page is for the maintainer. amba-office is developed inside the AMBA desktop app
repository, which is where it is tested together with the app. This public repository is a
generated copy of the crate: the maintainer syncs it from AMBA and imports outside
contributions back. Two scripts in the AMBA repository do this, `scripts/oss-export.mjs --sync`
and `scripts/oss-import.mjs`. The sync never rewrites history; it adds one commit on top of
the current one.

## The normal cycle

1. Work in AMBA and merge to its `main` after the full gate passes.
2. Make a local checkout of this repository (once), and keep it clean.
3. Sync: `node scripts/oss-export.mjs --sync <clone> --author @<file>` (add `--dry-run` first to
   see the added, changed and deleted files). The script adds one commit,
   "Sync from AMBA <short sha>", with the new changelog lines and an `AMBA-Sync: <full sha>`
   trailer, and records the same sha in `.amba-sync`.
4. Review the commit in the clone (`git show --stat`), run `cargo test --locked`,
   `cargo clippy --all-targets -- -D warnings` and `cargo deny check` there, then push.
5. To release: bump the version and changelog in AMBA, sync, tag the sync commit, publish the
   crate and create the GitHub release.

Files that exist only in this repository (for example issue templates added on GitHub) are
listed in `.oss-keep` at the root, one path per line, or `dir/` for a whole directory. The sync
leaves them alone; everything else tracked here is replaced by the generated tree and files
that left the crate are deleted. The export refuses files from the host test corpus, office
files over 1 MB, and any text that must not be public.

## Outside pull requests

1. Review and discuss on GitHub as usual. Do not merge on GitHub; leave the pull request
   approved, or merge it into a scratch branch for the next step.
2. In AMBA, on a new branch (never `main`):
   `node scripts/oss-import.mjs <clone> <old-sha>..<new-sha>`, or save a patch with
   `git format-patch` and use `--patch <file>`. The commits are applied under
   `src-tauri/crates/amba-office/` with their original authors and an
   `Imported-From: <public sha>` trailer. A patch that touches paths outside the crate,
   the root `Cargo.lock` or the root `Cargo.toml` is refused and the paths are listed; port
   those changes by hand.
3. Run the AMBA gate, then merge the branch to AMBA `main`.
4. Sync. The script accepts the public commits because their shas appear as `Imported-From`
   trailers in AMBA; the sync commit then replaces them with the same content, so the two
   histories do not fork. Public commits that were never imported make the sync stop and
   tell you to run the import first.

## A hotfix

Fix it in AMBA first, with a test, merge, and sync. Do not commit directly to this repository:
the next sync would either refuse (foreign commit) or overwrite the change. If a fix really
must land here first, import it into AMBA straight away as above.

## An embargoed security fix

The order matters, so that nothing becomes public early:

1. Fix privately in AMBA. Keep the details out of commit messages, changelog lines and test
   names until the release; the public repository, the crate and the advisory must not
   describe it yet.
2. Release the AMBA app with the fix, so users of the app are covered first.
3. Sync, review, and push.
4. Publish the crate (bump the patch version).
5. Publish the GitHub security advisory, naming the fixed version.

Before the release nothing about the fix goes into this repository, its issues or pull requests,
the crate changelog, or any file that the sync exports. Reports come in through GitHub private
vulnerability reporting (see [SECURITY.md](../SECURITY.md)); keep the discussion there.

## Pausing the sync

Create `.agent/oss-sync-paused` in the AMBA repository with the reason as its text (for
example "embargoed fix in flight"). While it exists, `--sync` refuses and prints the reason.
Resume by deleting the file; the next sync then carries everything merged in the meantime as
one commit.
