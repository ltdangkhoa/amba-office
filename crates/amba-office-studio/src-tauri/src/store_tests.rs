use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use amba_office_session::{
    Actor, Amendment, DocKind, Hash, NewRevision, RevisionId, RevisionStore, StoreError, WriteMeta,
};

use crate::store::{synced, Limits, Store};

/// A folder of its own for each test, removed at the end.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new() -> Folder {
        let name = format!("office-studio-{}", uuid::Uuid::new_v4().simple());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path.canonicalize().unwrap())
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn store(at: &Folder) -> Store {
    Store::new(at.path().join("revisions"), Limits::default(), |_| true)
}

fn record_as(s: &Store, key: &str, before: &[u8], after: &[u8], who: &Actor) -> RevisionId {
    let meta = WriteMeta::new(who, "test").with_reason("because");
    let new = NewRevision::new(key, before, Hash::of(after), DocKind::Workbook, &meta);
    let id = s.record(new.with_summary("A1")).unwrap().unwrap();
    s.tidy(key);
    id
}

fn record(s: &Store, key: &str, before: &[u8]) -> RevisionId {
    record_as(s, key, before, b"after", &Actor::Owner)
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    n.sort();
    n
}

fn has(s: &Store, key: &str, id: &RevisionId) -> bool {
    s.snapshot(key, id).is_ok()
}

#[test]
fn a_copy_comes_back_with_what_was_noted_also_after_a_restart() {
    let dir = Folder::new();
    let agent = Actor::agent("helper", Some("run-1".into()));
    let s = store(&dir);
    let a = record(&s, "k1", b"one");
    let b = record_as(&s, "k1", b"two", b"three", &agent);
    drop(s);
    let s = store(&dir);
    assert_eq!(s.snapshot("k1", &a).unwrap(), b"one");
    assert_eq!(s.snapshot("k1", &b).unwrap(), b"two");
    let info = s.info("k1", &b).unwrap();
    assert_eq!(info.actor, agent);
    assert_eq!(info.before_hash, Hash::of(b"two"));
    assert_eq!(info.after_hash, Some(Hash::of(b"three")));
    assert_eq!(info.kind, DocKind::Workbook);
    assert_eq!(s.info("k1", &a).unwrap().actor, Actor::Owner);
    let c = record(&s, "k1", b"four");
    assert!(c.as_str() > b.as_str() && b.as_str() > a.as_str());
}

#[test]
fn the_bytes_with_a_hash_are_found_in_the_copies_of_that_file_only() {
    let dir = Folder::new();
    let s = store(&dir);
    record(&s, "k1", b"one");
    record(&s, "k2", b"two");
    let find = |key, bytes: &[u8]| s.bytes_with_hash(key, &Hash::of(bytes)).unwrap();
    assert_eq!(find("k1", b"one"), Some(b"one".to_vec()));
    assert_eq!(find("k1", b"two"), None);
    assert_eq!(find("none", b"one"), None);
}

#[test]
fn abandon_removes_the_copy_and_nothing_else() {
    let dir = Folder::new();
    let s = store(&dir);
    let (a, b) = (record(&s, "k1", b"one"), record(&s, "k1", b"two"));
    s.abandon("k1", &b).unwrap();
    assert!(has(&s, "k1", &a));
    assert_eq!(s.snapshot("k1", &b), Err(StoreError::NotFound));
    assert_eq!(s.info("k1", &b), Err(StoreError::NotFound));
    assert_eq!(names(&dir.path().join("revisions/k1")).len(), 2);
    s.abandon("k1", &b).unwrap();
}

#[test]
fn typing_that_goes_on_moves_the_end_of_its_change_and_keeps_the_copy() {
    let dir = Folder::new();
    let s = store(&dir);
    assert!(s.can_amend());
    let a = record(&s, "k1", b"one");
    let on = |from: &[u8], to: &[u8]| s.amend(Amendment::new("k1", &a, Hash::of(from), to));
    on(b"after", b"after2").unwrap();
    on(b"after2", b"after23").unwrap();
    let noted = s.info("k1", &a).unwrap();
    assert_eq!(noted.before_hash, Hash::of(b"one"));
    assert_eq!(noted.after_hash, Some(Hash::of(b"after23")));
    assert_eq!(s.snapshot("k1", &a).unwrap(), b"one");
    // Something else was written in between: the change stays as it is.
    assert!(matches!(on(b"after", b"x"), Err(StoreError::Failed(_))));
    assert_eq!(s.info("k1", &a).unwrap(), noted);
    assert_eq!(names(&dir.path().join("revisions/k1")).len(), 2);
    s.abandon("k1", &a).unwrap();
    assert_eq!(on(b"after23", b"x"), Err(StoreError::NotFound));
    assert!(names(&dir.path().join("revisions/k1")).is_empty());
}

#[test]
fn a_damaged_copy_is_said_to_be_damaged() {
    let dir = Folder::new();
    let s = store(&dir);
    let a = record(&s, "k1", b"one");
    let file = |ext: &str| dir.path().join(format!("revisions/k1/{a}.{ext}"));
    std::fs::write(file("bak"), b"0ne").unwrap();
    assert_eq!(s.snapshot("k1", &a), Err(StoreError::Damaged));
    assert_eq!(s.bytes_with_hash("k1", &Hash::of(b"one")), Ok(None));
    // A sound twin is still found.
    record(&s, "k1", b"one");
    let found = s.bytes_with_hash("k1", &Hash::of(b"one")).unwrap();
    assert_eq!(found, Some(b"one".to_vec()));
    std::fs::write(file("json"), b"{").unwrap();
    assert_eq!(s.info("k1", &a), Err(StoreError::Damaged));
}

#[test]
fn a_disk_that_fails_is_an_error_and_leaves_nothing() {
    let dir = Folder::new();
    let meta = WriteMeta::new(&Actor::Owner, "test");
    let new = || NewRevision::new("k1", b"one", Hash::of(b"x"), DocKind::Workbook, &meta);
    // The folder of the file's copies is a file.
    let s = store(&dir);
    std::fs::write(dir.path().join("revisions/k1"), b"in the way").unwrap();
    assert!(matches!(s.record(new()), Err(StoreError::Failed(_))));
    assert_eq!(names(&dir.path().join("revisions")), [".lock", "k1"]);
    // The whole store is a file.
    let other = Folder::new();
    std::fs::write(other.path().join("revisions"), b"in the way").unwrap();
    assert!(store(&other).record(new()).is_err());
}

#[test]
fn a_copy_is_on_the_disk_with_its_folder_before_the_file_changes() {
    let dir = Folder::new();
    let s = store(&dir);
    let root = dir.path().join("revisions");
    synced::take();
    record(&s, "abc", b"one");
    // Both files of the copy were there. In the root: the lock and the new folder.
    assert_eq!(synced::take(), [(root.join("abc"), 2), (root.clone(), 2)]);
    record(&s, "abc", b"two");
    assert_eq!(synced::take(), [(root.join("abc"), 4)]);
}

/// A folder that may not be read cannot be synced, but it can be written.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_synced_does_not_stop_the_change() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Folder::new();
    let s = store(&dir);
    record(&s, "abc", b"one");
    let folder = dir.path().join("revisions").join("abc");
    let set = |m| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(m)).unwrap();
    set(0o300);
    let meta = WriteMeta::new(&Actor::Owner, "test");
    let new = NewRevision::new("abc", b"two", Hash::of(b"x"), DocKind::Workbook, &meta);
    let kept = s.record(new);
    set(0o700);
    let id = kept.unwrap().unwrap();
    assert_eq!(s.snapshot("abc", &id).unwrap(), b"two");
}

#[test]
fn an_id_or_key_cannot_lead_out_of_the_store() {
    let dir = Folder::new();
    let s = store(&dir);
    record(&s, "k1", b"one");
    std::fs::write(dir.path().join("x.bak"), b"mine").unwrap();
    std::fs::write(dir.path().join("x.json"), b"{}").unwrap();
    for id in ["../../x", "", ".", "a/b"] {
        let id = RevisionId::new(id);
        assert_eq!(s.snapshot("k1", &id), Err(StoreError::NotFound));
        assert!(s.abandon("k1", &id).is_err());
    }
    assert!(s.snapshot("../..", &RevisionId::new("x")).is_err());
    assert!(dir.path().join("x.bak").exists());
}

#[test]
fn a_start_removes_what_a_crash_left() {
    let dir = Folder::new();
    let s = store(&dir);
    let a = record(&s, "k1", b"one");
    let folder = dir.path().join("revisions/k1");
    std::fs::write(folder.join(".00000002-b.bak.amba-1.tmp"), b"tw").unwrap();
    std::fs::write(folder.join("00000002-b.bak"), b"two").unwrap();
    // While the first studio runs, a second one touches nothing.
    drop(store(&dir));
    assert_eq!(names(&folder).len(), 4);
    drop(s);
    let s = store(&dir);
    assert_eq!(names(&folder).len(), 2);
    assert!(has(&s, "k1", &a));
}

#[test]
fn a_file_keeps_its_newest_copies_up_to_the_limit() {
    let dir = Folder::new();
    let limits = Limits {
        copies: 3,
        ..Limits::default()
    };
    let s = Store::new(dir.path().join("revisions"), limits, |_| true);
    let ids: Vec<_> = (0..5u8).map(|i| record(&s, "k1", &[i])).collect();
    let left: Vec<bool> = ids.iter().map(|id| has(&s, "k1", id)).collect();
    assert_eq!(left, [false, false, true, true, true]);
    assert_eq!(Limits::default().copies, 200);
}

#[test]
fn a_file_keeps_its_newest_copy_even_when_it_is_over_the_size_limit() {
    let dir = Folder::new();
    let limits = Limits {
        file_bytes: 10_000,
        ..Limits::default()
    };
    let s = Store::new(dir.path().join("revisions"), limits, |_| true);
    let a = record(&s, "k1", &[1; 4_000]);
    let b = record(&s, "k1", &[2; 4_000]);
    assert!(has(&s, "k1", &a) && has(&s, "k1", &b));
    let c = record(&s, "k1", &[3; 4_000]);
    assert!(!has(&s, "k1", &a) && has(&s, "k1", &b) && has(&s, "k1", &c));
    let d = record(&s, "k1", &[4; 20_000]);
    assert!(!has(&s, "k1", &c) && has(&s, "k1", &d));
}

/// The write that a copy was made for can still fail. Then the copy before it is the newest again.
#[test]
fn a_failed_write_does_not_cost_the_copy_before_it() {
    let dir = Folder::new();
    let limits = Limits {
        copies: 1,
        file_bytes: 5_000,
        total_bytes: 5_000,
    };
    let s = Store::new(dir.path().join("revisions"), limits, |_| true);
    let a = record(&s, "k1", &[1; 4_000]);
    let meta = WriteMeta::new(&Actor::Owner, "test");
    let before = [2; 4_000];
    let new = NewRevision::new("k1", &before, Hash::of(b"x"), DocKind::Workbook, &meta);
    let b = s.record(new).unwrap().unwrap();
    assert!(has(&s, "k1", &a) && has(&s, "k1", &b));
    s.abandon("k1", &b).unwrap();
    s.tidy("k1");
    assert!(has(&s, "k1", &a));
}

/// Makes a copy look as if it was made `hours` ago.
fn age(dir: &Folder, key: &str, id: &RevisionId, hours: u64) {
    let path = dir.path().join(format!("revisions/{key}/{id}.bak"));
    let time = SystemTime::now() - Duration::from_secs(hours * 3600);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[test]
fn the_whole_store_drops_copies_of_closed_files_first_and_never_the_newest_of_an_open_one() {
    let dir = Folder::new();
    // Copies of 10,000 bytes and a note of some hundred: three fit.
    let limits = Limits {
        total_bytes: 34_000,
        ..Limits::default()
    };
    let all_closed = Arc::new(AtomicBool::new(false));
    let closed = Arc::clone(&all_closed);
    let s = Store::new(dir.path().join("revisions"), limits, move |key| {
        !closed.load(Ordering::SeqCst) && key.starts_with("open")
    });
    let old = record(&s, "open1", &[1; 10_000]);
    age(&dir, "open1", &old, 9);
    let new = record(&s, "open1", &[2; 10_000]);
    age(&dir, "open1", &new, 8);
    let shut = record(&s, "shut1", &[3; 10_000]);
    age(&dir, "shut1", &shut, 1);

    // The copy of the closed file goes, although it is the youngest and its only one.
    let other = record(&s, "open2", &[4; 10_000]);
    age(&dir, "open2", &other, 7);
    assert!(!has(&s, "shut1", &shut));
    assert!(has(&s, "open1", &old) && has(&s, "open1", &new) && has(&s, "open2", &other));

    // Then the older copies of open files.
    let third = record(&s, "open3", &[5; 10_000]);
    assert!(!has(&s, "open1", &old));
    assert!(has(&s, "open1", &new) && has(&s, "open2", &other) && has(&s, "open3", &third));

    // Four open files with one copy each are over the limit, and all stay.
    let fourth = record(&s, "open4", &[6; 10_000]);
    assert!(has(&s, "open1", &new) && has(&s, "open2", &other));
    assert!(has(&s, "open3", &third) && has(&s, "open4", &fourth));

    // Once closed they count as any other, the oldest first. The file just changed keeps its own.
    all_closed.store(true, Ordering::SeqCst);
    let fifth = record(&s, "shut2", &[7; 10_000]);
    assert!(!has(&s, "open1", &new) && !has(&s, "open2", &other));
    assert!(has(&s, "open3", &third) && has(&s, "open4", &fourth) && has(&s, "shut2", &fifth));
}

#[test]
fn the_limits_of_the_store_are_the_agreed_ones() {
    let l = Limits::default();
    let mb = 1024 * 1024;
    assert_eq!(
        (l.copies, l.file_bytes, l.total_bytes),
        (200, 500 * mb, 2048 * mb)
    );
}

#[cfg(unix)]
#[test]
fn others_cannot_read_the_copies() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Folder::new();
    let _s = store(&dir);
    let mode = std::fs::metadata(dir.path().join("revisions"))
        .unwrap()
        .permissions();
    assert_eq!(mode.mode() & 0o777, 0o700);
}
