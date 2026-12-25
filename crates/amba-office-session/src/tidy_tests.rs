//! Cleaning a workbook: what goes and what stays, part by part in a file with macros, comments
//! and a pivot table; undo; and what happens when the file changed, someone else is writing, or
//! the write fails or is killed.

use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use amba_office::verifier::package::Package;
use amba_office::xlsx::pivot::fixture::sales_book;

use super::*;
use crate::atomic::fault;
use crate::test_store::{assert_sound, host_session, refusal, Desk};
use crate::{Actor, BusyPhase, Holder, Limits, SessionEvent, StoreError};

const DATA: &str = "xl/worksheets/sheet1.xml";
/// The rows of `Data`, its header included. Its content ends in column D.
const ROWS: u64 = 6;

/// `text` with `new` in front of the only `mark`.
fn before(text: String, mark: &str, new: &str) -> String {
    assert_eq!(text.matches(mark).count(), 1, "{mark}");
    text.replace(mark, &format!("{new}{mark}"))
}

/// Changes the part `name`.
fn change(p: &mut Package, name: &str, f: impl FnOnce(String) -> String) {
    let old = p.read_str(name).unwrap();
    p.write(name, f(old).into_bytes());
}

/// A pivot table on the cells of `Data`, a macro project, a comment on A2; and what makes a file
/// heavy: two empty cells at the far end of every row of `Data`, the second with a format of its
/// own, and a named style nobody uses.
fn heavy_book() -> Vec<u8> {
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut p = Package::open(sales_book(false)).unwrap();
    change(&mut p, "[Content_Types].xml", |s| {
        let s = s.replace(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        );
        let new = concat!(
            r#"<Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/>"#,
            r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#,
            r#"<Override PartName="/xl/comments1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>"#,
        );
        before(s, "</Types>", new)
    });
    change(&mut p, "xl/_rels/workbook.xml.rels", |s| {
        let new = r#"<Relationship Id="rIdMacros" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/>"#;
        before(s, "</Relationships>", new)
    });
    p.write(
        "xl/vbaProject.bin",
        (0..9_000u32).map(|i| (i * 7) as u8).collect(),
    );
    p.write(
        "xl/comments1.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><comments xmlns="{MAIN}"><authors><author>An</author></authors><commentList><comment ref="A2" authorId="0"><text><t>Checked</t></text></comment></commentList></comments>"#).into_bytes(),
    );
    p.write(
        "xl/drawings/vmlDrawing1.vml",
        br##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"/><v:shape id="_x0000_s1025" type="#_x0000_t202" style="visibility:hidden"><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>0</x:Column></x:ClientData></v:shape></xml>"##.to_vec(),
    );
    let rels = "xl/worksheets/_rels/sheet1.xml.rels";
    assert!(!p.has(rels));
    p.write(
        rels,
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/comments" Target="../comments1.xml"/><Relationship Id="rId2" Type="{REL}/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/></Relationships>"#).into_bytes(),
    );
    let styles = p.read_str(STYLES_PART).unwrap();
    let own = styles[styles.find("<cellXfs").unwrap()..styles.find("</cellXfs>").unwrap()]
        .matches("<xf ")
        .count();
    change(&mut p, STYLES_PART, |s| {
        let xf = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#;
        let s = before(s, "</cellStyleXfs>", xf);
        let centered = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center"/></xf>"#;
        let s = before(s, "</cellXfs>", centered);
        before(s, "</cellStyles>", r#"<cellStyle name="Old" xfId="1"/>"#)
    });
    change(&mut p, DATA, |s| {
        let mut rows = s.split("</row>");
        let mut out = rows.next().unwrap().to_string();
        for (i, row) in rows.enumerate() {
            let n = i + 1;
            out += &format!(r#"<c r="XFB{n}"/><c r="XFC{n}" s="{own}"/></row>{row}"#);
        }
        let drawing = format!(r#"<legacyDrawing xmlns:r="{REL}" r:id="rId2"/>"#);
        before(out, "</worksheet>", &drawing)
    });
    p.save().unwrap()
}

fn desk() -> Desk {
    Desk::new("a.xlsm", heavy_book())
}

fn grid() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid").with_stamp("An")
}

/// Cleans the file as the owner who saw `base`, cells with a format of their own too.
fn tidy(d: &Desk, base: &Version) -> Result<TidyOutcome, SessionError> {
    d.session.tidy(&d.target, true, base, &grid(), &|_| {})
}

fn undo(d: &Desk, out: &TidyOutcome) {
    let rev = out.write.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &grid())
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
}

/// Every entry in order: its name and its compressed bytes.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut a = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut all = Vec::new();
    for i in 0..a.len() {
        let mut f = a.by_index_raw(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        all.push((f.name().unwrap().to_string(), v));
    }
    all
}

/// The parts that are not the same in both, compared one by one.
fn changed(old: &[u8], new: &[u8]) -> Vec<String> {
    let (old, new) = (entries(old), entries(new));
    let names = |e: &[(String, Vec<u8>)]| e.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    assert_eq!(names(&old), names(&new));
    let mut out: Vec<String> = old
        .into_iter()
        .zip(new)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0)
        .collect();
    out.sort();
    out
}

fn part(bytes: &[u8], name: &str) -> String {
    Package::open(bytes.to_vec())
        .unwrap()
        .read_str(name)
        .unwrap()
}

#[test]
fn what_is_not_cleaned_stays_the_same_part_by_part() {
    let kept = [
        "xl/vbaProject.bin",
        "xl/comments1.xml",
        "xl/drawings/vmlDrawing1.vml",
        "xl/pivotTables/pivotTable1.xml",
        "xl/pivotCache/pivotCacheDefinition1.xml",
        "xl/pivotCache/pivotCacheRecords1.xml",
    ];
    let info = |d: &Desk| d.session.tidy_info(&d.path).unwrap();
    for own in [false, true] {
        let d = desk();
        let found = info(&d);
        assert_eq!(
            (found.same_format_cells, found.own_format_cells),
            (ROWS, ROWS)
        );
        assert_eq!((found.named_styles, found.unused_named_styles), (2, 1));
        assert_eq!((found.removable_cells, found.bloated), (2 * ROWS, false));

        let heard = RefCell::new(Vec::new());
        let progress = |p| heard.borrow_mut().push(p);
        let out = d
            .session
            .tidy(&d.target, own, &d.version(), &grid(), &progress)
            .unwrap();
        use TidyPhase::*;
        assert_eq!(*heard.borrow(), [Scanning, Removing, Verifying, Writing]);
        let cells = if own { 2 * ROWS } else { ROWS };
        assert_eq!((out.removed_cells, out.removed_styles), (cells, 1));
        assert_eq!(out.bytes_before, d.original.len() as u64);
        assert_eq!(out.write.bytes_written, d.bytes().len());
        assert_eq!(out.write.version, Some(d.version()));
        d.check(1);
        let kept_as = d.host.kept.lock().unwrap()[0].clone();
        assert_eq!(kept_as.cells, 0);
        assert_eq!(
            kept_as.summary,
            format!("cleaned the file ({cells} empty cells, 1 unused cell styles)")
        );

        let after = d.bytes();
        assert_eq!(
            changed(&d.original, &after),
            ["docProps/core.xml", STYLES_PART, DATA]
        );
        let names: Vec<String> = entries(&after).into_iter().map(|(n, _)| n).collect();
        for part in kept {
            assert!(names.iter().any(|n| n == part), "{part}");
        }
        // The sheet is the old one without those cells.
        let mut want = part(&d.original, DATA);
        for n in 1..=ROWS {
            want = want.replace(&format!(r#"<c r="XFB{n}"/>"#), "");
        }
        let got = part(&after, DATA);
        assert_eq!(got.contains("XFC1"), !own);
        if own {
            let from = want.find(r#"<c r="XFC1" s=""#).unwrap() + r#"<c r="XFC1" s=""#.len();
            let style = &want[from..from + want[from..].find('"').unwrap()].to_string();
            for n in 1..=ROWS {
                want = want.replace(&format!(r#"<c r="XFC{n}" s="{style}"/>"#), "");
            }
        }
        let no_size = |s: &str| {
            let from = s.find("<dimension").unwrap();
            let to = from + s[from..].find("/>").unwrap();
            format!("{}{}", &s[..from], &s[to..])
        };
        assert_eq!(no_size(&got), no_size(&want));
        assert!(!part(&after, STYLES_PART).contains(r#"name="Old""#));
        assert!(visible_diff(&d.original, &after).unwrap().is_empty());

        // The open view is the new file's.
        let left = info(&d);
        assert_eq!((left.same_format_cells, left.unused_named_styles), (0, 0));
        assert_eq!(left.own_format_cells, if own { 0 } else { ROWS });
        undo(&d, &out);
        assert_eq!(info(&d), found);
    }
}

#[test]
fn a_clean_file_and_other_formats_are_refused() {
    let d = desk();
    tidy(&d, &d.version()).unwrap();
    let saved = d.bytes();
    let (code, text) = refusal(tidy(&d, &d.version()));
    assert_eq!(code, "nothing_to_clean");
    assert_eq!(text, "nothing to clean in this file");
    assert!(d.bytes() == saved);
    d.check(1);

    for (name, bytes) in [
        ("a.xls", amba_office::xls::test_writer::sample_book()),
        ("a.xlsb", amba_office::xlsb::test_writer::sample()),
    ] {
        let d = Desk::new(name, bytes);
        refusal(tidy(&d, &d.version()));
        d.assert_untouched();
    }
}

/// The check in front of the write: a sheet that looks different, a part that changed.
#[test]
fn a_copy_that_looks_different_is_refused() {
    let old = heavy_book();
    let with = |name: &str, f: &dyn Fn(String) -> String| {
        let mut p = Package::open(old.clone()).unwrap();
        change(&mut p, name, f);
        p.save().unwrap()
    };
    let scope = EditScope::default();
    assert_eq!(check_unchanged(&old, &old, &scope), Ok(()));
    let value = with(DATA, &|s| {
        assert!(s.contains("<v>40</v>"));
        s.replace("<v>40</v>", "<v>41</v>")
    });
    assert_eq!(visible_diff(&old, &value).unwrap().len(), 1);
    let (code, text) = refusal(check_unchanged(&old, &value, &scope));
    assert_eq!(code, "verification");
    assert!(
        text.starts_with("verification failed, nothing was written: "),
        "{text}"
    );
    // The cell is declared, so only the comparison of the sheets can tell.
    let mut declared = EditScope::default();
    declared.cell("Data", 4, 3);
    let (_, text) = refusal(check_unchanged(&old, &value, &declared));
    assert_eq!(
        text,
        "the cleaned file would look different, nothing was written: Data: the cell at Some((5, 4)) changed"
    );
}

#[test]
fn a_file_that_changed_is_refused() {
    let d = desk();
    let seen = d.version();
    let first = tidy(&d, &seen).unwrap();
    let saved = d.bytes();
    let stale = tidy(&d, &seen);
    assert!(
        matches!(&stale, Err(SessionError::Conflict { current, .. }) if *current == first.write.version),
        "{stale:?}"
    );
    assert!(d.bytes() == saved);
    d.check(1);

    // Changed by a program that takes no lock, after everything was worked out.
    let d = desk();
    let path = d.path.clone();
    fault::on_rename(move || std::fs::write(path, b"another program").unwrap());
    let refused = tidy(&d, &d.version());
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert_eq!(d.bytes(), b"another program");
    assert!(d.host.kept.lock().unwrap().is_empty());

    // Changed while the sheets are looked at, before the lock is taken.
    let d = desk();
    let (path, seen) = (d.path.clone(), d.version());
    let mut other = heavy_book();
    other.extend([0; 8]);
    d.host.on_check(move |_, phase| {
        if matches!(phase, BusyPhase::BeforeLock) {
            std::fs::write(&path, &other).unwrap();
        }
        Ok(())
    });
    let refused = tidy(&d, &seen);
    assert!(matches!(refused, Err(SessionError::Conflict { .. })));
    assert!(d.host.kept.lock().unwrap().is_empty());
    assert_eq!(d.bytes().len(), d.original.len() + 8);
}

#[test]
fn a_file_someone_works_on_is_busy() {
    let d = desk();
    let held = crate::lock::lock_within(&d.path, std::time::Duration::ZERO).unwrap();
    std::thread::scope(|s| {
        let busy = s.spawn(|| tidy(&d, &d.version())).join().unwrap();
        assert!(matches!(busy, Err(SessionError::Busy { .. })), "{busy:?}");
    });
    drop(held);
    d.assert_untouched();

    // An agent that takes the file while the owner waits for the lock.
    d.host.on_check(|_, phase| match phase {
        BusyPhase::InsideLock => Err(Holder::named("an agent")),
        _ => Ok(()),
    });
    let taken = tidy(&d, &d.version());
    assert!(matches!(taken, Err(SessionError::Busy { .. })), "{taken:?}");
    d.assert_untouched();
}

/// Reading takes no lock, so it holds nothing up. Who reads meanwhile has the old file to the
/// end or is told that it changed, and never sees a mix of both.
#[test]
fn a_reader_meanwhile_sees_one_file() {
    let d = desk();
    let seen = d.version();
    let mut open = std::fs::File::open(&d.path).unwrap();
    let mut read = vec![0; 100];
    open.read_exact(&mut read).unwrap();
    // A view of its own with one of the two sheets read.
    let view = ViewWorkbook::open(&d.path).unwrap();
    let cells = view.sheet("Data").unwrap().cell_count();

    let out = tidy(&d, &seen).unwrap();
    open.read_to_end(&mut read).unwrap();
    assert!(read == d.original, "the open file is the old one, whole");
    assert_eq!(view.sheet("Data").unwrap().cell_count(), cells);
    let other = view.sheet("Pivot").err().unwrap();
    assert!(other.contains("changed on disk"), "{other}");
    let left = d.session.tidy_info(&d.path).unwrap();
    assert_eq!(left.removable_cells, 0, "who opens it now has the new file");

    // What the reader makes of the old file does not go over the new one.
    let saved = d.bytes();
    let agent = Actor::agent("reader", None);
    let m = WriteMeta::new(&agent, "tool");
    let base = Precondition::Version(seen);
    let late = d.session.replace(&d.target, read, &base, &m);
    assert!(matches!(late, Err(SessionError::Conflict { .. })));
    assert!(d.bytes() == saved);
    d.check(1);
    undo(&d, &out);
}

/// A progress that writes would come between the check and the write.
#[test]
fn a_write_from_the_progress_is_refused() {
    let d = desk();
    let inner = RefCell::new(Vec::new());
    let write = |_| {
        let any = Precondition::Any;
        let r = d.session.replace(&d.target, vec![1], &any, &grid());
        inner.borrow_mut().push(refusal(r).1);
    };
    let base = d.version();
    let out = d.session.tidy(&d.target, true, &base, &grid(), &write);
    out.unwrap();
    assert_eq!(inner.borrow().len(), 4);
    assert!(inner.borrow().iter().all(|m| m.contains("planner")));
    d.check(1);
}

#[test]
fn an_error_before_the_replacement_leaves_the_old_file() {
    let d = desk();
    fault::fill_disk();
    let full = tidy(&d, &d.version());
    assert!(
        matches!(&full, Err(SessionError::Failed { stage, .. }) if *stage == Stage::Write),
        "{full:?}"
    );
    assert_eq!(d.host.abandoned.lock().unwrap().len(), 1);
    d.assert_untouched();

    // No undo copy, no write.
    let d = desk();
    d.host
        .on_record(|_| Err(StoreError::Failed("no space".into())));
    assert_eq!(
        tidy(&d, &d.version()).unwrap_err(),
        SessionError::failed(Stage::Record, "no space")
    );
    d.assert_untouched();
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let d = desk();
    let mode = || std::fs::metadata(&d.path).unwrap().permissions().mode() & 0o7777;
    for m in [0o600, 0o640, 0o444] {
        std::fs::set_permissions(&d.path, std::fs::Permissions::from_mode(m)).unwrap();
        let out = tidy(&d, &d.version()).unwrap();
        assert_eq!(mode(), m, "{m:o}");
        undo(&d, &out);
        assert_eq!(mode(), m, "{m:o}");
    }
}

/// A cleaning that is held, and killed, by the test below.
#[test]
#[ignore = "run by a_killed_cleaning_leaves_a_whole_file"]
fn killed_tidy() {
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
    let base = Version::of_file(path.as_ref()).unwrap();
    let t = Target::new(path, "a.xlsm");
    let _ = session.tidy(&t, true, &base, &grid(), &|_| {});
    unreachable!("held before");
}

#[test]
fn a_killed_cleaning_leaves_a_whole_file() {
    for after in [false, true] {
        let d = desk();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "tidy::tests::killed_tidy"])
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
        if after {
            let left = d.session.tidy_info(&d.path).unwrap();
            assert_eq!(left.removable_cells, 0, "wholly the new file");
        } else {
            assert!(d.bytes() == d.original, "wholly the old file");
        }
    }
}
