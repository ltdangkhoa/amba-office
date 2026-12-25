use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use super::*;
use crate::test_dir::{symlink, TestDir};

/// Uses of the file's slot, the table's own included; 0 when the table does not have it.
fn uses(path: &Path) -> usize {
    guard(&SLOTS)
        .get(&key_of(path))
        .map_or(0, Arc::strong_count)
}

/// Waits until `n` threads hold or wait for the file.
fn until_uses(path: &Path, n: usize) {
    while uses(path) != n + 1 {
        thread::yield_now();
    }
}

#[test]
fn locks_of_different_files_nest() {
    let dir = TestDir::new();
    let (a, b) = (dir.file("a.xlsx", b"a"), dir.file("b.json", b"b"));
    let first = lock(&a).unwrap();
    let second = lock(&b).unwrap();
    assert!(is_locked(&a) && is_locked(&b));
    drop(first);
    assert!(!is_locked(&a) && is_locked(&b));
    drop(second);
    assert!(!is_locked(&b));
}

#[test]
fn the_same_file_on_the_same_thread_is_an_error() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let held = lock(&a).unwrap();
    assert!(matches!(lock(&a), Err(LockError::SameThread(_))));
    assert!(matches!(
        lock_within(&a, Duration::from_secs(60)),
        Err(LockError::SameThread(_))
    ));
    assert!(is_locked(&a), "the refusal does not release the lock");
    drop(held);
    assert!(lock(&a).is_ok());
}

#[test]
fn a_second_thread_waits_and_then_gets_the_lock() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let held = lock(&a).unwrap();
    let (tx, rx) = mpsc::channel();
    thread::scope(|s| {
        s.spawn(|| {
            let _mine = lock(&a).unwrap();
            tx.send(()).unwrap();
        });
        until_uses(&a, 2);
        assert!(rx.try_recv().is_err(), "it got a held lock");
        drop(held);
        rx.recv_timeout(Duration::from_secs(30))
            .expect("it gets the freed lock");
    });
}

#[test]
fn waiting_stops_at_the_limit() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let held = lock(&a).unwrap();
    thread::scope(|s| {
        s.spawn(|| {
            assert!(matches!(
                lock_within(&a, Duration::ZERO),
                Err(LockError::TimedOut(_))
            ));
            let limit = Duration::from_millis(30);
            let start = Instant::now();
            assert!(matches!(
                lock_within(&a, limit),
                Err(LockError::TimedOut(_))
            ));
            assert!(start.elapsed() >= limit);
        });
    });
    drop(held);
    assert!(
        lock_within(&a, Duration::ZERO).is_ok(),
        "a free lock needs no wait"
    );
}

#[test]
fn a_limited_wait_gets_a_lock_freed_in_time() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let held = lock(&a).unwrap();
    thread::scope(|s| {
        // Also a limit the clock cannot add: it waits like `lock`.
        let waiters = [Duration::from_secs(60), Duration::MAX].map(|limit| {
            s.spawn({
                let a = &a;
                move || lock_within(a, limit).map(drop)
            })
        });
        until_uses(&a, 3);
        drop(held);
        for w in waiters {
            assert_eq!(w.join().unwrap(), Ok(()));
        }
    });
}

#[test]
fn a_panic_releases_the_lock() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let died = thread::scope(|s| {
        s.spawn(|| {
            let _held = lock(&a).unwrap();
            panic!("expected by this test");
        })
        .join()
    });
    assert!(died.is_err());
    assert!(!is_locked(&a));
    assert!(lock_within(&a, Duration::ZERO).is_ok());
}

#[test]
fn a_symlink_and_its_target_share_a_lock() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let link = dir.path().join("link.xlsx");
    if !symlink(&a, &link) {
        return;
    }
    let _held = lock(&a).unwrap();
    assert!(is_locked(&link));
    assert!(matches!(lock(&link), Err(LockError::SameThread(_))));
}

/// Windows does not tell the case of names apart.
#[cfg(windows)]
#[test]
fn a_name_in_another_case_shares_the_lock() {
    let dir = TestDir::new();
    let a = dir.file("Tháng.xlsx", b"a");
    let _held = lock(&a).unwrap();
    let same = dir.path().join("tHÁNG.XLSX");
    assert!(is_locked(&same));
    assert!(matches!(lock(&same), Err(LockError::SameThread(_))));
}

#[test]
fn a_file_keeps_its_lock_when_it_is_created() {
    let dir = TestDir::new();
    let real = dir.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let linked = dir.path().join("linked");
    if !symlink(&real, &linked) {
        return;
    }
    // Neither the file nor its folder exists yet, and the path goes through a symlink.
    let new = linked.join("sub").join("new.xlsx");
    let held = lock(&new).unwrap();
    assert!(is_locked(&real.join("sub").join("new.xlsx")));
    std::fs::create_dir(real.join("sub")).unwrap();
    std::fs::write(&new, b"x").unwrap();
    assert!(is_locked(&new));
    assert!(matches!(lock(&new), Err(LockError::SameThread(_))));
    drop(held);
    assert!(!is_locked(&new));
}

#[test]
fn one_holder_at_a_time_and_unused_slots_go_away() {
    let dir = TestDir::new();
    let a = dir.file("a.xlsx", b"a");
    let (inside, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    thread::scope(|s| {
        for t in 0..8 {
            let (a, inside, done) = (&a, &inside, &done);
            s.spawn(move || {
                for i in 0..200 {
                    // Some give up at once, so slots are also left by waiters that never held.
                    let limit = if (t + i) % 3 == 0 {
                        Duration::ZERO
                    } else {
                        Duration::from_secs(60)
                    };
                    let Ok(_held) = lock_within(a, limit) else {
                        continue;
                    };
                    assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0, "two holders");
                    done.fetch_add(1, Ordering::SeqCst);
                    inside.fetch_sub(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert!(done.load(Ordering::SeqCst) > 0);
    assert_eq!(uses(&a), 0, "the table keeps no unused slot");
}
