//! Two writers of one file. Each case holds one of them at a known step, so the outcome does not
//! depend on timing; [`Desk::check`] then proves that nothing was lost or left behind.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use amba_office::numfmt::Locale;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use serde_json::json;

use crate::test_store::Desk;
use crate::{
    Actor, BusyPhase, CellBatch, CellEdit, CellEditOutcome, Hash, Holder, Limits, OpsOptions,
    Precondition, Recorded, Session, SessionError, SessionEvent, StoreError, Target, Version,
    WriteMeta, WriteOutcome,
};

/// One sheet `Data`: a header row, numbers in A and a formula over them in F1.
pub(super) fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    ws.write_string(0, 0, "Mã").unwrap();
    for r in 1..5u32 {
        ws.write_number(r, 0, f64::from(r)).unwrap();
    }
    let sum = rust_xlsxwriter::Formula::new("SUM(A2:A5)").set_result("10");
    ws.write_formula(0, 5, sum).unwrap();
    crate::test_store::as_saved(wb.save_to_buffer().unwrap())
}

pub(super) fn agent() -> Actor {
    Actor::agent("agent", Some("run-1".into()))
}

pub(super) fn owner_types(
    s: &Session,
    t: &Target,
    (row, col): (u32, u32),
    value: &str,
    base: &Version,
) -> Result<CellEditOutcome, SessionError> {
    let cells = [CellEdit::new(row, col, value)];
    let batch = CellBatch::new("Data", &cells, Locale::EnUs);
    s.edit_cells(t, batch, base, &WriteMeta::new(&Actor::Owner, "grid"))
}

pub(super) fn set(cell: &str, value: impl Into<serde_json::Value>) -> Vec<Op> {
    let cells = json!([{ "ref": cell, "value": value.into() }]);
    parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }])).unwrap()
}

pub(super) fn agent_sets(
    s: &Session,
    t: &Target,
    cell: &str,
    value: f64,
) -> Result<WriteOutcome, SessionError> {
    s.apply_ops(
        t,
        &set(cell, value),
        &Precondition::Any,
        OpsOptions::default(),
        &WriteMeta::new(&agent(), "edit"),
    )
}

pub(super) fn number(path: &Path, row: u32, col: u32) -> Option<f64> {
    let bytes = std::fs::read(path).unwrap();
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let found = match sheet.cell(row, col)?.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    };
    found
}

/// Holds the writer for whom `who` is true in `record`, once: `reached` says it is there, and it
/// goes on after `go`.
fn hold_in_record(d: &Desk, who: fn(&Actor) -> bool) -> (Receiver<()>, Sender<()>) {
    let (tell, reached) = channel();
    let (go, wait) = channel::<()>();
    let mut wait = Some(wait);
    d.host.on_record(move |actor| {
        if who(actor) {
            if let Some(wait) = wait.take() {
                tell.send(()).unwrap();
                wait.recv().unwrap();
            }
        }
        Ok(())
    });
    (reached, go)
}

/// `tell` once the agent is about to wait for the lock.
fn when_agent_waits(d: &Desk) -> Receiver<()> {
    let (tell, waits) = channel();
    d.host.on_check(move |actor, phase| {
        if *actor != Actor::Owner && phase == BusyPhase::BeforeLock {
            tell.send(()).unwrap();
        }
        Ok(())
    });
    waits
}

fn is_conflict<T>(r: &Result<T, SessionError>) -> bool {
    matches!(r, Err(SessionError::Conflict { .. }))
}

#[test]
fn case_1_an_owner_edit_during_an_agent_write_is_busy_then_stale_then_lands() {
    let limits = Limits::default().with_owner_wait(Duration::ZERO);
    let d = Desk::with("a.xlsx", book(), limits);
    let base = d.version();
    let (reached, go) = hold_in_record(&d, |a| *a != Actor::Owner);
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| agent_sets(&d.session, &d.target, "B2", 7.0));
        reached.recv().unwrap();
        let busy = owner_types(&d.session, &d.target, (2, 1), "8", &base);
        assert_eq!(busy.unwrap_err(), SessionError::busy(Holder::default()));
        go.send(()).unwrap();
        writer.join().unwrap().unwrap();
    });
    let stale = owner_types(&d.session, &d.target, (2, 1), "8", &base);
    let Err(SessionError::Conflict { current, .. }) = stale else {
        panic!("{stale:?}");
    };
    assert_eq!(current, Some(d.version()));
    owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    assert_eq!(number(&d.path, 1, 1), Some(7.0), "the agent's cell");
    assert_eq!(number(&d.path, 2, 1), Some(8.0), "the owner's cell");
    d.check(2);
}

#[test]
fn case_2_agent_operations_wait_for_the_owner_and_build_on_the_edit() {
    let d = Desk::new("a.xlsx", book());
    let base = d.version();
    let (reached, go) = hold_in_record(&d, |a| *a == Actor::Owner);
    let waits = when_agent_waits(&d);
    std::thread::scope(|scope| {
        let owner = scope.spawn(|| owner_types(&d.session, &d.target, (2, 1), "8", &base));
        reached.recv().unwrap();
        let writer = scope.spawn(|| agent_sets(&d.session, &d.target, "B2", 7.0));
        waits.recv().unwrap();
        go.send(()).unwrap();
        owner.join().unwrap().unwrap();
        writer.join().unwrap().unwrap();
    });
    assert_eq!(number(&d.path, 1, 1), Some(7.0));
    assert_eq!(number(&d.path, 2, 1), Some(8.0));
    d.check(2);
}

#[test]
fn case_3_a_guard_that_changes_its_mind_inside_the_lock_refuses() {
    let d = Desk::new("a.xlsx", book());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    d.host.on_check(move |_, phase| {
        seen.lock().unwrap().push(phase);
        match phase {
            BusyPhase::BeforeLock => Ok(()),
            BusyPhase::InsideLock => Err(Holder::named("agent")),
        }
    });
    let busy = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    assert_eq!(
        busy.unwrap_err(),
        SessionError::busy(Holder::named("agent"))
    );
    assert_eq!(
        *asked.lock().unwrap(),
        [BusyPhase::BeforeLock, BusyPhase::InsideLock]
    );
    assert!(d.host.told().is_empty());
    d.assert_untouched();
}

#[test]
fn case_4_a_replacement_made_from_old_bytes_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let read = d.bytes();
    owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    let actor = agent();
    let meta = WriteMeta::new(&actor, "script");
    let old = Precondition::Hash(Hash::of(&read));
    let refused = d.session.replace(&d.target, read, &old, &meta);
    assert!(is_conflict(&refused), "{refused:?}");
    assert_eq!(number(&d.path, 2, 1), Some(8.0));
    d.check(1);
}

#[test]
fn case_5_a_store_that_fails_stops_the_write() {
    let d = Desk::new("a.xlsx", book());
    d.host
        .on_record(|_| Err(StoreError::Failed("no space".into())));
    let failed = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    let why = failed.unwrap_err();
    assert_eq!(
        why,
        SessionError::failed(crate::Stage::Record, "no space"),
        "{why:?}"
    );
    assert_eq!(d.host.told(), ["intent", "dropped"]);
    d.assert_untouched();
}

#[cfg(unix)]
#[test]
fn case_6_a_write_that_fails_takes_its_revision_back() {
    use std::os::unix::fs::PermissionsExt;
    let d = Desk::new("a.xlsx", book());
    let mode = |m| std::fs::set_permissions(d.dir.path(), std::fs::Permissions::from_mode(m));
    let folder = d.dir.path().to_path_buf();
    d.host.on_record(move |_| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        Ok(())
    });
    let failed = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    mode(0o755).unwrap();
    assert!(
        matches!(
            failed,
            Err(SessionError::Failed {
                stage: crate::Stage::Write,
                ..
            })
        ),
        "{failed:?}"
    );
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    assert_eq!(d.host.told(), ["intent", "dropped"]);
    d.assert_untouched();
}

/// Another writer waits while the owner's edit finishes, and writes at once after it. The
/// owner's answer still names the owner's bytes: with the other version in it, the next edit
/// would be made on cells the owner has never seen.
#[test]
fn case_7_the_answer_names_the_bytes_that_were_written() {
    let d = Desk::new("a.xlsx", book());
    let base = d.version();
    let (reached, go) = hold_in_record(&d, |a| *a == Actor::Owner);
    let waits = when_agent_waits(&d);
    // The version of the file as the lock is still held, right after the owner's write.
    let after_owner = Arc::new(Mutex::new(None));
    let (seen, path) = (after_owner.clone(), d.path.clone());
    d.host.on_event(move |e| {
        if let SessionEvent::Written {
            actor: Actor::Owner,
            after_hash,
            ..
        } = e
        {
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(Hash::of(&bytes), *after_hash);
            *seen.lock().unwrap() = Some(Version::of_file(&path).unwrap());
        }
    });
    let (owner, other) = std::thread::scope(|scope| {
        let owner = scope.spawn(|| owner_types(&d.session, &d.target, (2, 1), "8", &base));
        reached.recv().unwrap();
        let writer = scope.spawn(|| agent_sets(&d.session, &d.target, "B2", 7.0));
        waits.recv().unwrap();
        go.send(()).unwrap();
        let other = writer.join().unwrap().unwrap();
        (owner.join().unwrap().unwrap(), other)
    });
    let owner = owner.write.version;
    assert!(owner.is_some());
    assert_eq!(owner, *after_owner.lock().unwrap());
    assert_eq!(other.version, Some(d.version()));
    assert_ne!(owner, other.version);
    let next = owner_types(&d.session, &d.target, (3, 1), "9", &owner.unwrap());
    assert!(is_conflict(&next), "the owner has not seen the other write");
    d.check(2);
}

#[test]
fn case_8_of_two_that_create_a_file_one_succeeds() {
    for _ in 0..20 {
        let d = Desk::new("a.xlsx", book());
        let new = d.dir.path().join("new.xlsx");
        let start = Barrier::new(2);
        let create = |value: f64| {
            // Without a store key: `check` below is about the other file.
            let t = Target::without_revisions(&*new);
            let actor = agent();
            let meta = WriteMeta::new(&actor, "create");
            start.wait();
            let ops = set("B2", value);
            d.session
                .create(&t, book(), &ops, OpsOptions::default(), &meta)
        };
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| create(1.0));
            let b = scope.spawn(|| create(2.0));
            (a.join().unwrap(), b.join().unwrap())
        });
        let (won, lost, value) = if a.is_ok() { (a, b, 1.0) } else { (b, a, 2.0) };
        assert_eq!(won.unwrap().recorded, Recorded::NewFile);
        assert!(is_conflict(&lost), "{lost:?}");
        assert_eq!(number(&new, 1, 1), Some(value), "the winner's file stands");
        crate::test_store::assert_sound(&new);
        assert_eq!(d.names(), ["a.xlsx", "new.xlsx"]);
        assert!(d.bytes() == d.original);
    }
}

/// A small generator with a fixed seed (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// The owner reloads on a conflict and tries again when busy; the agent just writes. Every
/// write that was answered with success is in the file at the end.
#[test]
fn case_9_two_hundred_rounds_lose_nothing() {
    const ROUNDS: u32 = 200;
    let limits = Limits::default().with_owner_wait(Duration::from_millis(1));
    let d = Desk::with("a.xlsx", book(), limits);
    let start = Barrier::new(2);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut dice = Dice(0x5EED);
            let mut base = d.version();
            start.wait();
            for i in 0..ROUNDS {
                let value = (1_000 + i).to_string();
                loop {
                    match owner_types(&d.session, &d.target, (10 + i, 1), &value, &base) {
                        Ok(out) => {
                            base = out.write.version.unwrap_or_else(|| d.version());
                            break;
                        }
                        Err(SessionError::Conflict { .. }) => base = d.version(),
                        Err(SessionError::Busy { .. }) => std::thread::yield_now(),
                        Err(e) => panic!("{e}"),
                    }
                }
                for _ in 0..dice.below(50) {
                    std::thread::yield_now();
                }
            }
            done.store(true, Ordering::SeqCst);
        });
        scope.spawn(|| {
            let mut dice = Dice(0xACE);
            start.wait();
            for i in 0..ROUNDS {
                let cell = format!("C{}", 11 + i);
                agent_sets(&d.session, &d.target, &cell, f64::from(2_000 + i)).unwrap();
                for _ in 0..dice.below(50) {
                    std::thread::yield_now();
                }
            }
        });
    });
    assert!(done.load(Ordering::SeqCst));
    let wb = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let number = |row, col| match sheet.cell(row, col).map(|c| c.value) {
        Some(CellValue::Number(n)) => n,
        other => panic!("({row}, {col}): {other:?}"),
    };
    for i in 0..ROUNDS {
        assert_eq!(number(10 + i, 1), f64::from(1_000 + i), "owner {i}");
        assert_eq!(number(10 + i, 2), f64::from(2_000 + i), "agent {i}");
    }
    d.check(2 * ROUNDS as usize);
}

/// A file that is made has the same numbers as one that is there, however its path is spelled.
#[test]
fn the_numbers_of_the_writes_go_on_after_the_file_is_made() {
    let d = Desk::new("a.xlsx", book());
    std::fs::create_dir(d.dir.path().join("sub")).unwrap();
    let t = Target::new(d.dir.path().join("sub/../new.xlsx"), "new.xlsx");
    let meta = WriteMeta::new(&Actor::Owner, "test");
    let made = d
        .session
        .create(&t, book(), &[], OpsOptions::default(), &meta);
    made.unwrap();
    agent_sets(&d.session, &t, "C2", 1.0).unwrap();
    agent_sets(&d.session, &t, "C3", 2.0).unwrap();
    let events = d.host.events.lock().unwrap();
    let seqs = events.iter().filter_map(|e| match e {
        SessionEvent::Intent { seq, .. } => Some(*seq),
        _ => None,
    });
    assert_eq!(seqs.collect::<Vec<_>>(), [1, 2, 3]);
}
