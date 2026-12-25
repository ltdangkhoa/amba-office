//! Files that another program has open on Windows. Such a program says what others may still do
//! with the file: office programs let them read it, some let them do nothing.

use std::fs::File;
use std::io::{Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use crate::atomic::fault;
use crate::race_tests::{book, number, owner_types};
use crate::test_dir::hold;
use crate::test_store::Desk;
use crate::{atomic_write, Actor, BusyPhase, Limits, SessionError, Stage, WriteMeta};

/// Others may do nothing with the file, read it, or all they like.
const NOTHING: u32 = 0;
const READ: u32 = 1;
const ALL: u32 = 1 | 2 | 4;

/// Far longer than any write here takes.
const LONG: Duration = Duration::from_secs(60);

fn desk(wait: Duration) -> Desk {
    Desk::with("a.xlsx", book(), Limits::default().with_owner_wait(wait))
}

fn by_another_program<T>(r: &Result<T, SessionError>) -> bool {
    matches!(r, Err(SessionError::Busy { holder, .. }) if holder.is_another_program())
}

/// Closes `file` after a moment, on a thread of its own.
fn close_soon(file: File) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(file);
    });
}

#[test]
fn a_file_another_program_keeps_open_is_busy() {
    for (share, told) in [(NOTHING, &[][..]), (READ, &["intent", "dropped"][..])] {
        let wait = Duration::from_millis(100);
        let d = desk(wait);
        let base = d.version();
        let held = hold(&d.path, share);
        let start = Instant::now();
        let refused = owner_types(&d.session, &d.target, (2, 1), "8", &base);
        let took = start.elapsed();
        drop(held);
        assert!(by_another_program(&refused), "share {share}: {refused:?}");
        assert!(took >= wait && took < LONG / 2, "share {share}: {took:?}");
        // A revision that was recorded is taken back.
        assert_eq!(d.host.told(), told, "share {share}");
        assert_eq!(d.host.abandoned.lock().unwrap().len(), told.len() / 2);
        d.assert_untouched();
        // Closed, the file takes the same edit.
        owner_types(&d.session, &d.target, (2, 1), "8", &base).unwrap();
        assert_eq!(number(&d.path, 2, 1), Some(8.0));
        d.check(1);
    }
}

#[test]
fn a_file_closed_during_the_wait_is_written() {
    // Before the file is read.
    let d = desk(LONG);
    let base = d.version();
    let mut held = Some(hold(&d.path, NOTHING));
    d.host.on_check(move |_, phase| {
        if phase == BusyPhase::InsideLock {
            held.take().into_iter().for_each(close_soon);
        }
        Ok(())
    });
    owner_types(&d.session, &d.target, (2, 1), "8", &base).unwrap();
    assert_eq!(number(&d.path, 2, 1), Some(8.0));
    d.check(1);

    // Before the new file takes its place.
    let d = desk(LONG);
    let path = d.path.clone();
    fault::on_rename(move || close_soon(hold(&path, READ)));
    owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    assert_eq!(number(&d.path, 2, 1), Some(8.0));
    d.check(1);
}

/// The other program saves, then closes the file: its work is not replaced.
#[test]
fn what_another_program_saves_during_the_wait_is_kept() {
    let d = desk(LONG);
    let path = d.path.clone();
    fault::on_rename(move || {
        let mut held = hold(&path, READ);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            held.set_len(0).unwrap();
            held.write_all(b"another program").unwrap();
        });
    });
    let refused = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    assert!(
        matches!(refused, Err(SessionError::Conflict { .. })),
        "{refused:?}"
    );
    assert_eq!(d.bytes(), b"another program");
    assert_eq!(d.names(), ["a.xlsx"]);
    assert_eq!(d.host.told(), ["intent", "dropped"]);
    assert!(d.host.kept.lock().unwrap().is_empty());
}

/// Such a program goes on reading the old file.
#[test]
fn a_file_others_may_replace_is_written_while_it_is_open() {
    let d = desk(Duration::ZERO);
    let mut held = hold(&d.path, ALL);
    owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    let mut old = Vec::new();
    held.read_to_end(&mut old).unwrap();
    assert!(old == d.original, "the old bytes");
    drop(held);
    assert_eq!(number(&d.path, 2, 1), Some(8.0));
    d.check(1);
}

#[test]
fn a_write_without_a_session_leaves_a_held_file_alone() {
    let d = desk(LONG);
    for share in [NOTHING, READ] {
        let held = hold(&d.path, share);
        assert!(atomic_write(&d.path, b"new").is_err(), "share {share}");
        drop(held);
        d.assert_untouched();
    }
}

/// The attribute says no; waiting would not change it.
#[test]
fn a_read_only_file_is_refused_at_once_and_stays_read_only() {
    let d = desk(LONG);
    let set = |read_only| {
        let mut p = std::fs::metadata(&d.path).unwrap().permissions();
        p.set_readonly(read_only);
        std::fs::set_permissions(&d.path, p).unwrap();
    };
    set(true);
    let start = Instant::now();
    let refused = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    let took = start.elapsed();
    let still = std::fs::metadata(&d.path).unwrap().permissions().readonly();
    // Else the folder could not be removed everywhere.
    set(false);
    assert!(
        matches!(&refused, Err(SessionError::Failed { stage, .. }) if *stage == Stage::Write),
        "{refused:?}"
    );
    assert!(still && took < LONG / 2, "{took:?}");
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    d.assert_untouched();
}

/// Not damaged and not gone: the reason is the same as for a write.
#[test]
fn a_file_nobody_else_may_read_says_so_when_it_is_opened() {
    let xls = amba_office::xls::test_writer::sample_book();
    for (name, bytes) in [("a.xlsx", book()), ("a.xls", xls)] {
        let d = Desk::new(name, bytes);
        let held = hold(&d.path, NOTHING);
        let refused = d.session.views().get(&d.path).map(drop);
        assert!(by_another_program(&refused), "{name}: {refused:?}");
        drop(held);
        d.view();
    }
}

/// The undo of a write goes the same way as the write.
#[test]
fn an_undo_of_a_file_another_program_keeps_open_is_busy() {
    let d = desk(Duration::from_millis(100));
    let out = owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    let (saved, base) = (d.bytes(), d.version());
    let revision = out.write.recorded.revision().unwrap();
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let held = hold(&d.path, READ);
    let refused = d.session.undo(&d.target, revision, &base, &meta);
    drop(held);
    assert!(by_another_program(&refused), "{refused:?}");
    assert!(d.bytes() == saved);
    d.check(1);
    d.session.undo(&d.target, revision, &base, &meta).unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
    d.check(2);
}
