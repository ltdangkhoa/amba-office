//! What a write does to the disk, the store and the listener, when all goes well and when
//! something fails halfway.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;

use amba_office::numfmt::Locale;
use amba_office::text::FontLibrary;

use crate::atomic::fault;
use crate::race_tests::{agent, agent_sets, book, number, owner_types, set};
use crate::test_dir::symlink;
use crate::test_store::{assert_sound, host_session, Desk};
use crate::{
    Actor, CellBatch, CellEdit, Hash, Holder, Limits, NoRevisions, OpsOptions, Ports, Precondition,
    Recorded, RevisionId, Session, SessionError, SessionEvent, SheetRef, Stage, Target, TileArea,
    Version, WriteMeta,
};

fn grid() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid")
}

fn code<T: std::fmt::Debug>(r: Result<T, SessionError>) -> String {
    match r {
        Err(SessionError::Invalid { code, .. }) => code,
        other => panic!("{other:?}"),
    }
}

/// `b` typed into `row`, `col` of sheet `sheet`, then undone: the file is the original again.
fn edit_and_undo(d: &Desk, sheet: &str, row: u32, col: u32, value: &str) -> Vec<u8> {
    let cells = [CellEdit::new(row, col, value)];
    let batch = CellBatch::new(sheet, &cells, Locale::EnUs);
    let out = d
        .session
        .edit_cells(&d.target, batch, &d.version(), &grid())
        .unwrap();
    let saved = d.bytes();
    assert!(saved != d.original);
    assert_eq!(out.write.version, Some(d.version()));
    d.check(1);
    let rev = out.write.recorded.revision().unwrap();
    let undone = d
        .session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert_eq!(undone.after_hash, Hash::of(&d.original));
    assert!(d.bytes() == d.original, "byte for byte");
    d.check(2);
    saved
}

#[test]
fn a_cell_edit_recalculates_keeps_the_view_and_is_undone_byte_for_byte() {
    let d = Desk::new("a.xlsx", book());
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let out = owner_types(&d.session, &d.target, (1, 0), "100", &d.version()).unwrap();
    assert!(out.write.report.fast, "only the cell's text was replaced");
    assert_eq!(out.write.report.recalc.updated, 1);
    assert_eq!((out.cells[0].previous.as_str(), out.wrapped), ("1", false));
    assert_eq!(out.write.bytes_written, d.bytes().len());
    assert_eq!(number(&d.path, 0, 5), Some(109.0));
    // The view of the written version is there before anyone asks.
    assert!(d.session.views().cached(&d.path).is_some());
    let area = TileArea {
        row: 0,
        col: 5,
        rows: 1,
        cols: 1,
    };
    let version = out.write.version.as_ref();
    let kept = d
        .session
        .tile(&d.target, SheetRef::First, area, Locale::EnUs, version);
    let (fresh, _) = host_session(Limits::default());
    let read = fresh.tile(&d.target, SheetRef::First, area, Locale::EnUs, None);
    assert_eq!(kept.unwrap(), read.unwrap());
    {
        let kept = d.host.kept.lock().unwrap();
        assert_eq!(kept[0].cells, 1);
        assert!(!kept[0].summary.is_empty());
    }
    let rev = out.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original);
    d.check(2);
}

#[test]
fn older_formats_are_saved_in_their_own_format_and_undone_byte_for_byte() {
    let xls = Desk::new("a.xls", amba_office::xls::test_writer::sample_book());
    let saved = edit_and_undo(&xls, "Sổ", 0, 1, "4");
    assert!(saved.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    let xlsb = Desk::new("a.xlsb", amba_office::xlsb::test_writer::sample());
    let saved = edit_and_undo(&xlsb, "Chi tiết", 0, 0, "42");
    assert!(amba_office::xlsb::convert(&saved).is_ok());
}

#[test]
fn the_name_is_stamped_only_when_given() {
    let who = |d: &Desk| {
        let parts = amba_office::verifier::package::read_all(&d.bytes()).unwrap();
        String::from_utf8(parts["docProps/core.xml"].clone()).unwrap()
    };
    let d = Desk::new("a.xlsx", book());
    owner_types(&d.session, &d.target, (1, 1), "1", &d.version()).unwrap();
    assert!(!who(&d).contains("Bình"));
    let actor = agent();
    let meta = WriteMeta::new(&actor, "edit").with_stamp("Bình");
    let o = OpsOptions::default();
    d.session
        .apply_ops(&d.target, &set("B3", 2), &Precondition::Any, o, &meta)
        .unwrap();
    assert!(who(&d).contains("Bình"));
    d.check(2);
}

#[test]
fn a_full_disk_changes_nothing() {
    let d = Desk::new("a.xlsx", book());
    fault::fill_disk();
    let failed = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    assert!(
        matches!(
            failed,
            Err(SessionError::Failed {
                stage: Stage::Write,
                ..
            })
        ),
        "{failed:?}"
    );
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    d.assert_untouched();
    // The same edit again, once there is room.
    owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    d.check(1);
}

#[test]
fn a_file_that_is_deleted_or_moved_meanwhile_is_not_brought_back() {
    let d = Desk::new("a.xlsx", book());
    let path = d.path.clone();
    fault::on_rename(move || std::fs::remove_file(path).unwrap());
    let gone = owner_types(&d.session, &d.target, (2, 1), "8", &d.version());
    assert_eq!(gone.unwrap_err(), SessionError::NotFound);
    assert!(d.names().is_empty(), "{:?}", d.names());
    assert!(d.host.kept.lock().unwrap().is_empty());
    assert_eq!(d.host.told(), ["intent", "dropped"]);
    let base = Version::from("1:1");
    let gone = owner_types(&d.session, &d.target, (2, 1), "8", &base);
    assert_eq!(gone.unwrap_err(), SessionError::NotFound);

    let d = Desk::new("a.xlsx", book());
    let (from, to) = (d.path.clone(), d.dir.path().join("b.xlsx"));
    fault::on_rename(move || std::fs::rename(from, to).unwrap());
    let gone = agent_sets(&d.session, &d.target, "B2", 7.0);
    assert_eq!(gone.unwrap_err(), SessionError::NotFound);
    assert_eq!(d.names(), ["b.xlsx"]);
    assert!(std::fs::read(d.dir.path().join("b.xlsx")).unwrap() == d.original);
    assert!(d.host.kept.lock().unwrap().is_empty());
}

#[test]
fn a_save_by_another_program_just_before_the_rename_is_kept() {
    let d = Desk::new("a.xlsx", book());
    let path = d.path.clone();
    fault::on_rename(move || std::fs::write(path, b"another program").unwrap());
    let refused = agent_sets(&d.session, &d.target, "B2", 7.0);
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(d.bytes(), b"another program");
    assert!(d.host.kept.lock().unwrap().is_empty());

    let d = Desk::new("a.xlsx", book());
    let new = d.dir.path().join("new.xlsx");
    let other = new.clone();
    fault::on_rename(move || std::fs::write(other, b"another program").unwrap());
    let actor = agent();
    let meta = WriteMeta::new(&actor, "create");
    let t = Target::new(&*new, "new.xlsx");
    let refused = d
        .session
        .create(&t, book(), &[], OpsOptions::default(), &meta);
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(std::fs::read(&new).unwrap(), b"another program");
    assert_eq!(d.names(), ["a.xlsx", "new.xlsx"]);
}

/// The write is done; what happens to the file after it cannot make it an error.
#[test]
fn a_finished_write_is_a_success_even_when_its_version_is_not_known() {
    let d = Desk::new("a.xlsx", book());
    let path = d.path.clone();
    fault::on_renamed(move || std::fs::remove_file(path).unwrap());
    let out = owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
    assert_eq!(out.write.version, None, "read the file again");
    assert_eq!(d.host.told(), ["intent", "written"]);

    let d = Desk::new("a.xlsx", book());
    let path = d.path.clone();
    fault::on_renamed(move || std::fs::write(path, b"another program").unwrap());
    let out = agent_sets(&d.session, &d.target, "B2", 7.0).unwrap();
    assert_eq!(out.version, None, "not the other program's version");
}

/// A write that is held, and killed, by the test below.
#[test]
#[ignore = "run by a_killed_write_leaves_a_whole_file"]
fn killed_write() {
    let Ok(path) = std::env::var("AMBA_SESSION_KILL_FILE") else {
        return;
    };
    let after = std::env::var("AMBA_SESSION_KILL_AFTER").is_ok();
    let (session, host) = host_session(Limits::default());
    let wait = || {
        println!("\nheld");
        loop {
            std::thread::park();
        }
    };
    if after {
        host.on_event(move |e| {
            if matches!(e, SessionEvent::Written { .. }) {
                wait()
            }
        });
    } else {
        // The revision is recorded, the new bytes are in the temporary file.
        fault::on_rename(wait);
    }
    let _ = agent_sets(&session, &Target::new(path, "a.xlsx"), "B2", 7.0);
    unreachable!("held before");
}

#[test]
fn a_killed_write_leaves_a_whole_file() {
    for after in [false, true] {
        let d = Desk::new("a.xlsx", book());
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "write_tests::killed_write"])
            .args(["--ignored", "--nocapture"])
            .env("AMBA_SESSION_KILL_FILE", &d.path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if after {
            child.env("AMBA_SESSION_KILL_AFTER", "1");
        }
        let mut child = child.spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|l| l.unwrap() == "held"), "the write got there");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_sound(&d.path);
        let value = number(&d.path, 1, 1);
        if after {
            assert_eq!(value, Some(7.0), "wholly the new file");
        } else {
            assert!(d.bytes() == d.original, "wholly the old file");
        }
        // The lock died with its process: the next write goes through.
        owner_types(&d.session, &d.target, (2, 1), "8", &d.version()).unwrap();
        assert_eq!(number(&d.path, 2, 1), Some(8.0));
    }
}

#[test]
fn undo_is_for_the_same_actor_and_an_unchanged_file() {
    let d = Desk::new("a.xlsx", book());
    let mine = owner_types(&d.session, &d.target, (1, 1), "5", &d.version()).unwrap();
    let mine = mine.write.recorded.revision().unwrap().clone();
    let actor = agent();
    let theirs = WriteMeta::new(&actor, "undo");
    let refused = d.session.undo(&d.target, &mine, &d.version(), &theirs);
    assert_eq!(code(refused), "not_yours");

    // Typed over: the undo would take the later value away.
    let later = owner_types(&d.session, &d.target, (1, 1), "6", &d.version()).unwrap();
    let base = d.version();
    let refused = d.session.undo(&d.target, &mine, &base, &grid());
    let Err(SessionError::Conflict { current, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(current, Some(base));
    assert_eq!(number(&d.path, 1, 1), Some(6.0));
    d.check(2);
    // The later one undone, the first can go.
    let later = later.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, later, &d.version(), &grid())
        .unwrap();
    d.session
        .undo(&d.target, &mine, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original);
    d.check(4);

    let none = RevisionId::new("none");
    let missing = d.session.undo(&d.target, &none, &d.version(), &grid());
    assert_eq!(missing.unwrap_err(), SessionError::NotFound);
}

#[test]
fn a_session_without_a_store_does_not_write() {
    let d = Desk::new("a.xlsx", book());
    let ports = Ports::new(FontLibrary::bundled());
    let s = Session::new(ports.clone(), Limits::default());
    let refused = owner_types(&s, &d.target, (1, 1), "5", &d.version());
    assert_eq!(code(refused), "no_revision_store");
    d.assert_untouched();

    let s = Session::new(
        ports.with_revisions(Arc::new(NoRevisions)),
        Limits::default(),
    );
    let out = owner_types(&s, &d.target, (1, 1), "5", &d.version()).unwrap();
    assert_eq!(out.write.recorded, Recorded::No, "said, not silent");
    let t = Target::without_revisions(&*d.path);
    let out = owner_types(&d.session, &t, (1, 1), "6", &d.version()).unwrap();
    assert_eq!(out.write.recorded, Recorded::No);
}

/// A listener that writes would wait for a lock while it holds one. It gets an error at once,
/// for the same file and for another.
#[test]
fn a_listener_that_writes_gets_an_error() {
    let d = Desk::new("a.xlsx", book());
    let other = Target::new(d.dir.file("b.xlsx", &book()), "b.xlsx");
    let (s, t) = (d.session.clone(), d.target.clone());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let answers = seen.clone();
    d.host.on_event(move |_| {
        for t in [&t, &other] {
            answers.lock().unwrap().push(agent_sets(&s, t, "B2", 1.0));
            let locked = s.with_lock(&t.path, || ());
            assert!(locked.is_err());
        }
    });
    agent_sets(&d.session, &d.target, "B2", 7.0).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4, "two files at two events");
    for r in &*seen {
        assert!(
            matches!(
                r,
                Err(SessionError::Failed {
                    stage: Stage::Lock,
                    ..
                })
            ),
            "{r:?}"
        );
    }
    assert_eq!(number(&d.path, 1, 1), Some(7.0));
}

#[test]
fn copies_and_whole_files() {
    let d = Desk::new("a.xlsx", book());
    let copy = Target::new(d.dir.path().join("sub").join("copy.xlsx"), "copy");
    let out = d.session.save_as(&d.target, &copy, &grid()).unwrap();
    assert_eq!(out.recorded, Recorded::NewFile);
    assert!(std::fs::read(&copy.path).unwrap() == d.original);
    let again = d.session.save_as(&d.target, &copy, &grid());
    assert!(matches!(again, Err(SessionError::Conflict { .. })));
    let other = Target::new(d.dir.path().join("copy.xls"), "xls");
    let refused = d.session.save_as(&d.target, &other, &grid());
    assert_eq!(code(refused), "unsupported_type");
    assert!(!other.path.exists());

    // A file that is not there is not the file the bytes were made from.
    let missing = Target::new(d.dir.path().join("none.docx"), "none");
    let hash = Precondition::Hash(Hash::of(b"old"));
    let refused = d.session.replace(&missing, b"new".into(), &hash, &grid());
    assert_eq!(refused.unwrap_err(), SessionError::NotFound);
    assert!(!missing.path.exists());
}

/// The app's guard may know it too, on any system. The text it gives is not asked.
#[test]
fn a_refusal_says_whether_another_program_has_the_file() {
    let d = Desk::new("a.xlsx", book());
    for (holder, program) in [
        (Holder::another_program(), true),
        (Holder::named("another program"), false),
        (Holder::default(), false),
    ] {
        let known = holder.clone();
        d.host.on_check(move |_, _| Err(known.clone()));
        match owner_types(&d.session, &d.target, (1, 1), "5", &d.version()) {
            Err(SessionError::Busy { holder: said }) => {
                assert_eq!((said.is_another_program(), &said), (program, &holder))
            }
            other => panic!("{other:?}"),
        }
        d.assert_untouched();
    }
}

/// A name with Vietnamese letters and spaces, and a path longer than the 260 characters that
/// Windows allows a program that does not ask for more.
#[test]
fn a_long_path_and_any_letters_are_written_and_undone() {
    let name = "Báo cáo tháng 12 (bản cuối).xlsx";
    edit_and_undo(&Desk::new(name, book()), "Data", 1, 1, "5");

    let mut d = Desk::new(name, book());
    let mut folder = d.dir.path().to_path_buf();
    for n in 1..=6 {
        folder.push(format!(
            "Thư mục số {n} {}",
            "của phòng ".repeat(4).trim_end()
        ));
    }
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    assert!(path.to_str().unwrap().chars().count() > 260);
    std::fs::rename(&d.path, &path).unwrap();
    (d.target, d.path) = (Target::new(&*path, name), path);
    let out = owner_types(&d.session, &d.target, (1, 1), "5", &d.version()).unwrap();
    assert_eq!(number(&d.path, 1, 1), Some(5.0));
    let rev = out.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
    let left: Vec<_> = std::fs::read_dir(&folder).unwrap().collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[test]
fn a_link_stays_a_link() {
    let d = Desk::new("a.xlsx", book());
    let link = d.dir.path().join("link.xlsx");
    if !symlink(&d.path, &link) {
        return;
    }
    let t = Target::new(&*link, "a.xlsx");
    owner_types(&d.session, &t, (1, 1), "5", &d.version()).unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(number(&d.path, 1, 1), Some(5.0));
}

#[test]
fn refused_edits_change_nothing() {
    let d = Desk::new("a.xlsx", book());
    let edit = |sheet: &str, cells: &[CellEdit]| {
        let batch = CellBatch::new(sheet, cells, Locale::EnUs);
        d.session
            .edit_cells(&d.target, batch, &d.version(), &grid())
    };
    let cell = CellEdit::new(0, 0, "=SUM(");
    assert_eq!(code(edit("Data", &[])), "no_cells");
    assert_eq!(code(edit("Nope", std::slice::from_ref(&cell))), "no_sheet");
    assert_eq!(code(edit("Data", &vec![cell; 1_001])), "too_many_cells");
    let actor = agent();
    let meta = WriteMeta::new(&actor, "edit");
    let o = OpsOptions::default();
    // A change that no operation declared.
    let refused = d.session.apply_ops_with(
        &d.target,
        &set("B2", 1),
        &Precondition::Any,
        o,
        &meta,
        |wb| {
            let part = wb.sheet_part("Data")?;
            let value = amba_office::xlsx::cells::CellValue::Number(1.0);
            wb.write_cells(&part, &[(9, 9, value, None)])
        },
    );
    assert_eq!(code(refused), "verification");
    let csv = Target::new(d.dir.path().join("x.csv"), "x");
    let refused = d.session.apply_ops(&csv, &[], &Precondition::Any, o, &meta);
    assert_eq!(code(refused), "unsupported_type");
    d.assert_untouched();
}

/// Typing back what an edit reports: a formula that was stored plain stays so, an array formula is one
/// again.
#[test]
fn the_previous_text_goes_back_in_the_form_it_had() {
    let d = Desk::new("a.xlsx", crate::test_store::formulas_book());
    let write = |cells: &[CellEdit]| {
        let batch = CellBatch::new("S", cells, Locale::EnUs);
        d.session
            .edit_cells(&d.target, batch, &d.version(), &grid())
            .unwrap()
    };
    let out = write(&[CellEdit::new(1, 2, "7"), CellEdit::new(1, 3, "8")]);
    let plain: Vec<bool> = out.cells.iter().map(|c| c.previous_plain).collect();
    assert_eq!(plain, [true, false]);
    let back = out.cells.iter().map(|c| {
        let mut back = CellEdit::new(c.row, c.col, c.previous.clone());
        back.plain = c.previous_plain;
        back
    });
    write(&back.collect::<Vec<_>>());
    let wb = d.view();
    let s = wb.sheet("S").unwrap();
    assert!(!s.holds_array(1, 2) && s.holds_array(1, 3));
    assert_eq!(number(&d.path, 1, 2), Some(4.0));
    assert_eq!(number(&d.path, 1, 3), Some(90.0));
}
