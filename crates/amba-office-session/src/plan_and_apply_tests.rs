//! Planning and writing in one go: nothing comes between the two, and a file that is not the one
//! the caller saw is not planned on.

use std::cell::Cell;
use std::sync::mpsc::channel;

use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::ViewWorkbook;

use crate::plan_fill::plan_fill;
use crate::race_tests::{agent_sets, book, number, set};
use crate::test_store::{refusal, Desk};
use crate::{
    Actor, BusyPhase, CellArea, OpsOptions, SessionError, Stage, Version, WriteMeta, WriteOutcome,
};

/// A3 (2) filled down to A7.
fn fill_down(wb: &ViewWorkbook) -> Result<Vec<Op>, SessionError> {
    let rows = |last_row| CellArea {
        first_row: 2,
        first_col: 0,
        last_row,
        last_col: 0,
    };
    Ok(plan_fill(wb, "Data", rows(2), rows(6), false)?.ops)
}

fn write(
    d: &Desk,
    base: &Version,
    plan: impl FnOnce(&ViewWorkbook) -> Result<Vec<Op>, SessionError>,
) -> Result<WriteOutcome, SessionError> {
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    d.session
        .plan_and_apply(&d.target, base, OpsOptions::default(), &meta, plan)
}

/// The version a conflict names.
fn conflict(r: Result<WriteOutcome, SessionError>) -> Option<Version> {
    match r {
        Err(SessionError::Conflict { current, .. }) => current,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_plan_is_one_write_and_undone_in_one_step() {
    let d = Desk::new("a.xlsx", book());
    let out = write(&d, &d.version(), fill_down).unwrap();
    assert_eq!(out.version, Some(d.version()));
    assert_eq!(number(&d.path, 6, 0), Some(2.0));
    d.check(1);
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    d.session
        .undo(
            &d.target,
            out.recorded.revision().unwrap(),
            &d.version(),
            &meta,
        )
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
    d.check(2);
}

#[test]
fn a_file_changed_since_it_was_read_is_not_planned_on() {
    // By another writer of the app.
    let d = Desk::new("a.xlsx", book());
    let seen = d.version();
    agent_sets(&d.session, &d.target, "A3", 30.0).unwrap();
    let planned = Cell::new(false);
    let plan = |wb: &ViewWorkbook| {
        planned.set(true);
        fill_down(wb)
    };
    assert_eq!(conflict(write(&d, &seen, plan)), Some(d.version()));
    assert!(!planned.get(), "the plan did not run");
    assert_eq!(number(&d.path, 6, 0), None);
    d.check(1);

    // By another program, which leaves no trace in the session.
    let theirs = d.bytes();
    let d = Desk::new("a.xlsx", book());
    let seen = d.version();
    d.view();
    std::fs::write(&d.path, &theirs).unwrap();
    assert_eq!(conflict(write(&d, &seen, plan)), Some(d.version()));
    assert!(!planned.get(), "the plan did not run");
    assert!(d.bytes() == theirs);
    assert!(d.host.told().is_empty());
}

#[test]
fn a_file_another_program_changes_during_the_plan_is_kept() {
    let other = Desk::new("a.xlsx", book());
    agent_sets(&other.session, &other.target, "A3", 30.0).unwrap();
    let theirs = other.bytes();
    let d = Desk::new("a.xlsx", book());
    let out = write(&d, &d.version(), |wb| {
        let ops = fill_down(wb);
        std::fs::write(&d.path, &theirs).unwrap();
        ops
    });
    assert_eq!(conflict(out), Some(d.version()));
    assert!(d.bytes() == theirs);
}

#[test]
fn another_writer_waits_until_the_plan_is_written() {
    let d = Desk::new("a.xlsx", book());
    let (tell, waits) = channel();
    d.host.on_check(move |actor, phase| {
        if *actor != Actor::Owner && phase == BusyPhase::BeforeLock {
            tell.send(()).unwrap();
        }
        Ok(())
    });
    std::thread::scope(|scope| {
        let mut other = None;
        write(&d, &d.version(), |wb| {
            other = Some(scope.spawn(|| agent_sets(&d.session, &d.target, "A3", 30.0)));
            waits.recv().unwrap();
            fill_down(wb)
        })
        .unwrap();
        other.unwrap().join().unwrap().unwrap();
    });
    assert_eq!(
        number(&d.path, 6, 0),
        Some(2.0),
        "filled from what was read"
    );
    assert_eq!(number(&d.path, 2, 0), Some(30.0), "written after it");
    d.check(2);
}

#[test]
fn a_plan_that_refuses_writes_nothing() {
    let d = Desk::new("a.xlsx", book());
    let no = write(&d, &d.version(), |_| {
        Err(SessionError::invalid("no_cells", "no"))
    });
    assert_eq!(refusal(no), ("no_cells".into(), "no".into()));
    d.assert_untouched();
}

#[test]
fn a_plan_that_writes_is_refused_and_does_not_hang() {
    let d = Desk::new("a.xlsx", book());
    let mut inner = None;
    write(&d, &d.version(), |wb| {
        inner = Some(agent_sets(&d.session, &d.target, "A3", 30.0));
        fill_down(wb)
    })
    .unwrap();
    assert!(matches!(
        inner,
        Some(Err(SessionError::Failed {
            stage: Stage::Lock,
            ..
        }))
    ));
    assert_eq!(number(&d.path, 2, 0), Some(2.0));
    d.check(1);
    // The next write is not taken for one from inside a plan.
    d.session
        .apply_ops(
            &d.target,
            &set("A3", 31.0),
            &crate::Precondition::Any,
            OpsOptions::default(),
            &WriteMeta::new(&Actor::Owner, "grid"),
        )
        .unwrap();
}
