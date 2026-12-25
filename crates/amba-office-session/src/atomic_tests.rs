//! What a new file takes over from the old one, and new files on disks without links.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::atomic::{create, fault, replace};
use crate::test_dir::TestDir;
use crate::{atomic_write, sync_folder, SessionError, Stage};

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
    let mut n: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    n.sort();
    n
}

/// The one temporary file in `dir`.
fn temporary(dir: &Path) -> PathBuf {
    let name = names(dir).into_iter().find(|n| n.ends_with(".tmp"));
    dir.join(name.expect("a temporary file"))
}

fn failed_to_write<T: std::fmt::Debug>(r: Result<T, SessionError>) {
    let write = Stage::Write;
    assert!(
        matches!(&r, Err(SessionError::Failed { stage, .. }) if *stage == write),
        "{r:?}"
    );
}

#[test]
fn without_links_a_new_file_is_written_whole() {
    let dir = TestDir::new();
    let new = dir.path().join("new.xlsx");
    fault::no_links();
    let version = create(&new, b"mine").unwrap();
    assert_eq!(version, crate::Version::of_file(&new).ok());
    assert_eq!(std::fs::read(&new).unwrap(), b"mine");
    assert_eq!(names(dir.path()), ["new.xlsx"]);
}

#[test]
fn without_links_a_file_made_at_that_moment_is_kept() {
    let dir = TestDir::new();
    let new = dir.path().join("new.xlsx");
    let other = new.clone();
    fault::no_links();
    fault::on_rename(move || std::fs::write(other, b"another program").unwrap());
    let refused = create(&new, b"mine");
    assert!(
        matches!(refused, Err(SessionError::Conflict { .. })),
        "{refused:?}"
    );
    assert_eq!(std::fs::read(&new).unwrap(), b"another program");
    assert_eq!(names(dir.path()), ["new.xlsx"]);
}

#[test]
fn without_links_a_failed_write_leaves_no_half_file() {
    let dir = TestDir::new();
    let new = dir.path().join("new.xlsx");
    fault::no_links();
    // There was room for the temporary file, there is none for the second one.
    fault::on_rename(fault::fill_disk);
    failed_to_write(create(&new, b"mine"));
    assert!(names(dir.path()).is_empty(), "{:?}", names(dir.path()));
}

fn dated(p: &Path) -> SystemTime {
    std::fs::metadata(p).unwrap().modified().unwrap()
}

fn date(p: &Path, time: SystemTime) {
    let f = std::fs::File::options().write(true).open(p).unwrap();
    f.set_modified(time).unwrap();
}

/// The clock stands still for these writes: the file is dated a second ahead of it.
#[test]
fn writes_within_one_tick_have_versions_of_their_own() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"four");
    date(&a, SystemTime::now() + Duration::from_secs(1));
    let mut seen = vec![crate::Version::of_file(&a).unwrap()];
    let mut last = dated(&a);
    // The same size, another one, and the first again.
    for (n, bytes) in [&b"FOUR"[..], b"longer", b"four", b"Four"]
        .iter()
        .enumerate()
    {
        if n % 2 == 0 {
            let version = replace(&a, bytes, Duration::ZERO, || Ok(())).unwrap();
            assert_eq!(version, crate::Version::of_file(&a).ok());
        } else {
            atomic_write(&a, bytes).unwrap();
        }
        assert!(dated(&a) > last, "write {n}");
        last = dated(&a);
        let version = crate::Version::of_file(&a).unwrap();
        assert!(!seen.contains(&version), "write {n}: {version}");
        seen.push(version);
    }
}

#[test]
fn a_file_dated_next_year_is_replaced_by_one_of_today() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"four");
    let day = Duration::from_secs(24 * 60 * 60);
    date(&a, SystemTime::now() + 365 * day);
    atomic_write(&a, b"FOUR").unwrap();
    assert!(dated(&a) < SystemTime::now() + day);
}

#[test]
fn a_folder_that_cannot_be_synced_is_no_failure() {
    let dir = TestDir::new();
    sync_folder(dir.path());
    sync_folder(&dir.path().join("none"));
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use super::*;
    use crate::atomic::unix::mode_for;

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().mode() & 0o7777
    }

    fn set_mode(p: &Path, mode: u32) {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_replaced_file_keeps_its_permissions() {
        let dir = TestDir::new();
        let a = dir.file("a.xlsx", b"old");
        // Also one that its owner may only read, and one that is wider than the usual.
        for m in [0o600, 0o640, 0o444, 0o666, 0o755] {
            set_mode(&a, m);
            atomic_write(&a, b"new").unwrap();
            assert_eq!(mode(&a), m, "{m:o}");
            let folder = dir.path().to_path_buf();
            fault::on_rename(move || assert_eq!(mode(&temporary(&folder)), m, "{m:o}"));
            replace(&a, b"newer", Duration::ZERO, || Ok(())).unwrap();
            assert_eq!(mode(&a), m, "{m:o}");
            assert_eq!(std::fs::read(&a).unwrap(), b"newer");
        }
        assert_eq!(names(dir.path()), ["a.xlsx"]);
    }

    #[test]
    fn a_new_file_has_the_usual_permissions() {
        let dir = TestDir::new();
        let usual = mode(&dir.file("usual", b""));
        let a = dir.path().join("a.xlsx");
        atomic_write(&a, b"new").unwrap();
        assert_eq!(mode(&a), usual);
        for no_links in [false, true] {
            let b = dir.path().join(format!("{no_links}.xlsx"));
            if no_links {
                fault::no_links();
            }
            create(&b, b"new").unwrap();
            assert_eq!(mode(&b), usual);
        }
    }

    #[test]
    fn another_group_gets_no_more_than_everyone() {
        assert_eq!(mode_for(0o100640, true), 0o640);
        assert_eq!(mode_for(0o100640, false), 0o600);
        assert_eq!(mode_for(0o100664, false), 0o644);
        assert_eq!(mode_for(0o106755, true), 0o755);
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use std::os::macos::fs::MetadataExt as _;
        use std::process::Command;

        use super::*;

        fn run(program: &str, args: &[&str], file: &Path) -> String {
            let out = Command::new(program).args(args).arg(file).output().unwrap();
            assert!(out.status.success(), "{program} {args:?}: {out:?}");
            String::from_utf8(out.stdout).unwrap()
        }

        fn access_list(p: &Path) -> Vec<String> {
            let out = run("/bin/ls", &["-le"], p);
            out.lines().skip(1).map(str::to_string).collect()
        }

        #[test]
        fn a_replaced_file_keeps_its_tags() {
            let dir = TestDir::new();
            let a = dir.file("a.xlsx", b"old and longer than the new content");
            let tags = "com.apple.metadata:_kMDItemUserTags";
            run("/usr/bin/xattr", &["-w", tags, "red"], &a);
            atomic_write(&a, b"new").unwrap();
            assert_eq!(run("/usr/bin/xattr", &["-p", tags], &a).trim(), "red");
            assert_eq!(std::fs::read(&a).unwrap(), b"new");
            let before = crate::Version::of_file(&a).unwrap();
            let after = replace(&a, b"two", Duration::ZERO, || Ok(())).unwrap();
            assert_ne!(after, Some(before), "the time is that of the write");
            assert_eq!(run("/usr/bin/xattr", &["-p", tags], &a).trim(), "red");
        }

        /// The list also forbids to write the file, which must not stop its replacement.
        #[test]
        fn a_replaced_file_keeps_its_access_list() {
            let dir = TestDir::new();
            let a = dir.file("a.xlsx", b"old");
            run("/bin/chmod", &["+a", "everyone deny write"], &a);
            run("/bin/chmod", &["+a", "daemon allow read"], &a);
            let list = access_list(&a);
            assert_eq!(list.len(), 2, "{list:?}");
            atomic_write(&a, b"new").unwrap();
            assert_eq!(access_list(&a), list);
            assert_eq!(std::fs::read(&a).unwrap(), b"new");
        }

        #[test]
        fn a_replaced_file_keeps_its_group() {
            let dir = TestDir::new();
            let a = dir.file("a.xlsx", b"old");
            let was = std::fs::metadata(&a).unwrap().gid();
            // Groups that people on a Mac are in.
            let other = [20, 12, 61]
                .into_iter()
                .find(|g| *g != was && std::os::unix::fs::chown(&a, None, Some(*g)).is_ok());
            let Some(other) = other else { return };
            set_mode(&a, 0o640);
            atomic_write(&a, b"new").unwrap();
            let now = std::fs::metadata(&a).unwrap();
            assert_eq!((now.gid(), now.mode() & 0o777), (other, 0o640));
        }

        #[test]
        fn a_locked_file_is_refused_and_leaves_no_temporary_file() {
            let dir = TestDir::new();
            let a = dir.file("a.xlsx", b"old");
            run("/usr/bin/chflags", &["uchg"], &a);
            let refused = atomic_write(&a, b"new");
            let left = names(dir.path());
            run("/usr/bin/chflags", &["nouchg"], &a);
            assert!(refused.is_err());
            assert_eq!(left, ["a.xlsx"]);
            assert_eq!(std::fs::read(&a).unwrap(), b"old");
            run("/usr/bin/chflags", &["hidden"], &a);
            atomic_write(&a, b"new").unwrap();
            assert_eq!(std::fs::metadata(&a).unwrap().st_flags(), 0x8000);
        }
    }
}
