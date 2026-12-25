use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use amba_office::numfmt::Locale;
use amba_office::xlsx::tile_codec::mark_other_version;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use amba_office_session::{CellEdit, SessionEvent, Version};

use crate::changes::Saved;
use crate::edits::{
    edit_cells, save_copy, undo, CellInput, Close, Edited, Writes, CLOSE_AFTER, MAX_CELLS,
};
use crate::error::{Kind, StudioError};
use crate::files::{FileInfo, ReadOnly};
use crate::language::first_language;
use crate::store_tests::Folder;
use crate::watch::Report;
use crate::{fonts, own_page, store, views, Signals, Studio};

/// A studio over a folder with files in it.
pub(crate) struct Desk {
    pub(crate) dir: Folder,
    pub(crate) studio: Studio,
    signals: Signals,
}

fn book(rows: u32, first: &str) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    ws.write_string(0, 0, first).unwrap();
    for r in 1..rows {
        ws.write_number(r, 0, f64::from(r)).unwrap();
    }
    ws.set_tab_color("#FF8000");
    wb.add_worksheet()
        .set_name("Other")
        .unwrap()
        .set_hidden(true);
    wb.save_to_buffer().unwrap()
}

impl Desk {
    pub(crate) fn new() -> Desk {
        Desk::with(store::Limits::default())
    }

    fn with(limits: store::Limits) -> Desk {
        let dir = Folder::new();
        let (studio, signals) = Studio::new(dir.path().join("app/revisions"), limits);
        Desk {
            dir,
            studio,
            signals,
        }
    }

    pub(crate) fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Writes the file, opens it and shows its first sheet. Answers its id and version.
    pub(crate) fn show(&self, name: &str, bytes: &[u8]) -> (String, String) {
        let info = self.studio.files.add(&self.put(name, bytes)).unwrap();
        let version = self.version(&info.id);
        (info.id, version)
    }

    pub(crate) fn version(&self, id: &str) -> String {
        views::layout(&self.studio, id, None).unwrap().file_version
    }

    fn type_in(&self, id: &str, value: &str, base: &str) -> Result<Edited, StudioError> {
        let cell = CellInput {
            value: value.into(),
            ..CellInput::default()
        };
        edit_cells(&self.studio, id, "Data", vec![cell], base, Locale::EnUs)
    }

    pub(crate) fn reports(&self) -> Vec<Report> {
        let mut all = Vec::new();
        self.studio
            .watch
            .look(Instant::now(), |_, report| all.push(report));
        all
    }
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// A write of the file `id`, which the page read as `base`.
pub(crate) type Change = fn(&Desk, id: &str, base: &str) -> Result<Saved, StudioError>;

/// What holds for every kind of write: it is one revision and undo puts back the same bytes; a
/// file that another program changed meanwhile is left as that program wrote it; and when the
/// old bytes cannot be kept, nothing is written.
pub(crate) fn check_writes(before: &[u8], kinds: &[(&str, Change)]) {
    check_writes_of("a.xlsx", before, kinds);
}

/// [`check_writes`] of a file with this name.
pub(crate) fn check_writes_of(name: &str, before: &[u8], kinds: &[(&str, Change)]) {
    for (what, make) in kinds {
        let d = Desk::new();
        let (id, base) = d.show(name, before);
        let path = d.dir.path().join(name);
        let done = make(&d, &id, &base).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert!(read(&path) != before, "{what}");
        let now = Version::of_file(&path).unwrap().to_string();
        assert_eq!(done.file_version, now, "{what}");
        let rev = done.revision_id.unwrap();
        undo(&d.studio, &id, &rev, &done.file_version).unwrap();
        assert!(read(&path) == before, "{what}: undone byte for byte");
        assert_eq!(d.reports(), [], "{what}");
        assert_eq!(names(&d), [name], "{what}");

        let d = Desk::new();
        let (id, base) = d.show(name, before);
        let outside = book(3, "of another program");
        let path = d.put(name, &outside);
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Conflict, "{what}: {e:?}");
        assert!(read(&path) == outside, "{what}");

        let d = Desk::new();
        let (id, base) = d.show(name, before);
        let store = d.dir.path().join("app/revisions");
        std::fs::remove_dir_all(&store).unwrap();
        std::fs::write(&store, b"in the way").unwrap();
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(e.code, "record", "{what}");
        assert!(read(&d.dir.path().join(name)) == before, "{what}");
    }
}

/// The files of a folder, without the app's own.
fn names(desk: &Desk) -> Vec<String> {
    let entries = std::fs::read_dir(desk.dir.path()).unwrap();
    let mut n: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "app")
        .collect();
    n.sort();
    n
}

#[test]
fn an_edit_is_saved_and_undo_puts_back_the_same_bytes() {
    let d = Desk::new();
    let before = book(5, "old");
    let (id, base) = d.show("a.xlsx", &before);
    let path = d.dir.path().join("a.xlsx");
    let one = d.type_in(&id, "new", &base).unwrap();
    assert_eq!(one.cells[0].previous, "old");
    assert_ne!(read(&path), before);
    assert_eq!(
        one.file_version,
        Version::of_file(&path).unwrap().to_string()
    );
    let edited = read(&path);
    let two = d.type_in(&id, "newer", &one.file_version).unwrap();
    let rev = two.revision_id.unwrap();
    let back = undo(&d.studio, &id, &rev, &two.file_version).unwrap();
    assert_eq!(read(&path), edited);
    let first = one.revision_id.unwrap();
    undo(&d.studio, &id, &first, &back.file_version).unwrap();
    assert_eq!(read(&path), before);
    // Nothing of this is news to the page, and no temporary file is left.
    assert_eq!(d.reports(), []);
    assert_eq!(names(&d), ["a.xlsx"]);
}

/// As many changes as copies are kept can be undone: the copies that undoing keeps do not push
/// out the ones still needed. A state that was undone can still be put back.
#[test]
fn every_change_with_a_copy_can_be_undone() {
    let d = Desk::with(store::Limits {
        copies: 5,
        ..store::Limits::default()
    });
    let before = book(5, "old");
    let (id, mut base) = d.show("a.xlsx", &before);
    let path = d.dir.path().join("a.xlsx");
    let mut changes = Vec::new();
    for value in ["1", "2", "3", "4", "5"] {
        let e = d.type_in(&id, value, &base).unwrap();
        changes.push(e.revision_id.unwrap());
        base = e.file_version;
    }
    let edited = read(&path);
    let mut undone = Vec::new();
    for change in changes.iter().rev() {
        let u = undo(&d.studio, &id, change, &base).unwrap();
        undone.push(u.revision_id.unwrap());
        base = u.file_version;
    }
    assert_eq!(read(&path), before);
    for u in undone.iter().rev() {
        base = undo(&d.studio, &id, u, &base).unwrap().file_version;
    }
    assert_eq!(read(&path), edited);
}

#[test]
fn a_pasted_formula_moves_its_references() {
    let paste = |value: &str, from, row, col| {
        let from = Some(from);
        let cell = CellInput {
            row,
            col,
            value: value.into(),
            format: None,
            from,
            plain: false,
        };
        CellEdit::from(cell).value
    };
    assert_eq!(paste("=A1+$B$1", [0, 2], 2, 3), "=B3+$B$1");
    assert_eq!(paste("=A1", [1, 1], 0, 1), "=#REF!");
    assert_eq!(paste("=A1", [1, 1], 1, 1), "=A1");
    assert_eq!(paste("A1", [0, 0], 5, 5), "A1");
}

/// `n` cells from C3 on, ten in a row.
fn block(n: usize) -> Vec<CellInput> {
    let cell = |i: u32| CellInput {
        row: 2 + i / 10,
        col: 2 + i % 10,
        value: format!("{i}"),
        ..CellInput::default()
    };
    (0..n as u32).map(cell).collect()
}

#[test]
fn a_large_paste_is_saved_and_undone_as_one_change() {
    for n in [1_001, MAX_CELLS] {
        let d = Desk::new();
        let before = book(5, "old");
        let (id, base) = d.show("a.xlsx", &before);
        let path = d.dir.path().join("a.xlsx");
        let paste = |cells| edit_cells(&d.studio, &id, "Data", cells, &base, Locale::EnUs);
        let done = paste(block(n)).unwrap();
        assert_eq!(done.cells.len(), n);
        let saved = ViewWorkbook::from_bytes(read(&path)).unwrap();
        let sheet = saved.sheet("Data").unwrap();
        for i in [0, 999, 1_000, n as u32 - 1] {
            let cell = sheet.cell(2 + i / 10, 2 + i % 10).unwrap();
            assert_eq!(
                cell.value,
                CellValue::Number(f64::from(i)),
                "cell {i} of {n}"
            );
        }
        assert!(sheet.cell(2 + n as u32 / 10, 2 + n as u32 % 10).is_none());
        let rev = done.revision_id.unwrap();
        undo(&d.studio, &id, &rev, &done.file_version).unwrap();
        assert_eq!(read(&path), before, "{n} cells undone");
    }
}

#[test]
fn a_paste_over_the_limit_changes_nothing() {
    let d = Desk::new();
    let before = book(5, "old");
    let (id, base) = d.show("a.xlsx", &before);
    let cells = block(MAX_CELLS + 1);
    let e = edit_cells(&d.studio, &id, "Data", cells, &base, Locale::EnUs).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "too_many_cells"));
    assert_eq!(read(&d.dir.path().join("a.xlsx")), before);
    assert_eq!(d.version(&id), base);
}

#[test]
fn an_edit_on_an_old_version_changes_nothing() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book(5, "old"));
    let outside = book(6, "outside");
    let path = d.put("a.xlsx", &outside);
    let e = d.type_in(&id, "new", &base).unwrap_err();
    let now = Version::of_file(&path).unwrap();
    assert_eq!(
        (e.kind, e.current_version),
        (Kind::Conflict, Some(now.to_string()))
    );
    assert_eq!(read(&path), outside);
    assert_eq!(d.reports(), [Report::Changed(now.clone())]);
    d.type_in(&id, "new", now.as_str()).unwrap();
    assert_eq!(d.reports(), []);
}

/// The page read an outside change before the watcher saw it, and wrote on top. Its older undo
/// steps are from before that change, so it has to hear of it all the same.
#[test]
fn an_outside_change_is_told_even_when_an_own_edit_came_first() {
    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &book(5, "old"));
    d.put("a.xlsx", &book(6, "outside"));
    let base = d.version(&id);
    let out = d.type_in(&id, "new", &base).unwrap();
    assert!(d.signals.wake.try_recv().is_ok());
    let written = Version::from(out.file_version);
    assert_eq!(d.reports(), [Report::Changed(written)]);
}

#[test]
fn undo_after_an_outside_change_or_without_its_copy_is_refused() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book(5, "old"));
    let one = d.type_in(&id, "new", &base).unwrap();
    let rev = one.revision_id.unwrap();
    let outside = book(6, "outside");
    let path = d.put("a.xlsx", &outside);
    let now = Version::of_file(&path).unwrap();
    let e = undo(&d.studio, &id, &rev, now.as_str()).unwrap_err();
    assert_eq!(e.kind, Kind::Conflict);
    let e = undo(&d.studio, &id, "00000009-none", now.as_str()).unwrap_err();
    assert_eq!(e.code, "undo_gone");
    assert_eq!(read(&path), outside);
}

#[test]
fn a_store_that_fails_stops_the_write() {
    let d = Desk::new();
    let before = book(5, "old");
    let (id, base) = d.show("a.xlsx", &before);
    let store = d.dir.path().join("app/revisions");
    std::fs::remove_dir_all(&store).unwrap();
    std::fs::write(&store, b"in the way").unwrap();
    let e = d.type_in(&id, "new", &base).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Failed, "record"));
    assert_eq!(read(&d.dir.path().join("a.xlsx")), before);
    assert_eq!(names(&d), ["a.xlsx"]);
    assert_eq!(d.reports(), []);
}

#[test]
fn a_deleted_file_is_not_written_back() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book(5, "old"));
    std::fs::remove_file(d.dir.path().join("a.xlsx")).unwrap();
    let e = d.type_in(&id, "new", &base).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Failed, "not_found"));
    assert!(names(&d).is_empty());
}

/// Replacing a file asks its folder, not the file. Without a look at the file itself, one that
/// is protected would be written over.
#[test]
fn a_file_that_became_read_only_is_not_replaced() {
    let d = Desk::new();
    let before = book(5, "old");
    let (id, base) = d.show("a.xlsx", &before);
    let path = d.dir.path().join("a.xlsx");
    let was = std::fs::metadata(&path).unwrap().permissions();
    let mut locked = was.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    let e = d.type_in(&id, "new", &base).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "read_only"));
    assert_eq!(read(&path), before);
    let again = d.studio.files.add(&path).unwrap();
    assert_eq!((again.id, again.read_only), (id, Some(ReadOnly::Disk)));
    std::fs::set_permissions(&path, was).unwrap();
}

#[test]
fn a_copy_is_the_same_file_and_opens() {
    let d = Desk::new();
    let bytes = book(5, "old");
    let (id, _) = d.show("a.xlsx", &bytes);
    let copy = save_copy(&d.studio, &id, &d.dir.path().join("b.xlsx")).unwrap();
    assert_eq!(copy.name, "b.xlsx");
    assert_ne!(copy.id, id);
    assert_eq!(read(&d.dir.path().join("b.xlsx")), bytes);
    assert_eq!(read(&d.dir.path().join("a.xlsx")), bytes);
    // The copy is edited on its own.
    let base = d.version(&copy.id);
    d.type_in(&copy.id, "new", &base).unwrap();
    assert_eq!(read(&d.dir.path().join("a.xlsx")), bytes);
}

#[test]
fn a_copy_never_writes_over_a_file() {
    let d = Desk::new();
    let bytes = book(5, "old");
    let (id, _) = d.show("a.xlsx", &bytes);
    d.put("b.xlsx", b"mine");
    d.put("Plan 1.2.xlsx", b"mine too");
    let to = |name: &str| save_copy(&d.studio, &id, &d.dir.path().join(name)).unwrap_err();
    assert_eq!(to("b.xlsx").code, "exists");
    assert_eq!(to("a.xlsx").code, "exists");
    // The type is added after the system asked, so nobody was asked about this one.
    assert_eq!(to("Plan 1.2").code, "exists");
    assert_eq!(to("c.csv").code, "other_type");
    assert_eq!(to("none/c.xlsx").code, "write");
    assert_eq!(read(&d.dir.path().join("b.xlsx")), b"mine");
    assert_eq!(read(&d.dir.path().join("Plan 1.2.xlsx")), b"mine too");
    assert_eq!(read(&d.dir.path().join("a.xlsx")), bytes);
    assert_eq!(names(&d), ["Plan 1.2.xlsx", "a.xlsx", "b.xlsx"]);
}

#[test]
fn a_file_opened_twice_has_one_id_and_no_path() {
    let d = Desk::new();
    let path = d.put("a.xlsx", &book(5, "old"));
    let a = d.studio.files.add(&path).unwrap();
    let b = d.studio.files.add(&d.dir.path().join("./a.xlsx")).unwrap();
    assert_eq!(a, b);
    let text = serde_json::to_string(&a).unwrap();
    assert!(!text.contains(d.dir.path().parent().unwrap().to_str().unwrap()));
    d.studio.close(&a.id);
    assert_eq!(d.type_in(&a.id, "x", "1:1").unwrap_err().code, "closed");
    assert_eq!(d.studio.watch.turns().len(), 0);
}

#[test]
fn delimited_files_are_read_only_and_other_files_do_not_open() {
    let d = Desk::new();
    let (id, base) = d.show("a.csv", b"a,b\n1,2\n");
    let info: FileInfo = d.studio.files.add(&d.dir.path().join("a.csv")).unwrap();
    assert_eq!(info.read_only, Some(ReadOnly::Format));
    assert_eq!(
        d.type_in(&id, "x", &base).unwrap_err().code,
        "read_only_format"
    );
    assert_eq!(views::tabs(&d.studio, &id).unwrap().sheets.len(), 1);
    let opened = d
        .studio
        .open(&[d.put("a.txt", b"x"), d.dir.path().join("none.xlsx")]);
    assert!(opened.files.is_empty());
    let codes: Vec<_> = opened
        .failed
        .iter()
        .map(|f| f.error.code.as_str())
        .collect();
    assert_eq!(codes, ["unsupported_format", "not_found"]);
}

#[test]
fn a_package_with_a_password_is_said_to_have_one() {
    let d = Desk::new();
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.resize(600, 0);
    bytes.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
    bytes.resize(2048, 0);
    let info = d.studio.files.add(&d.put("a.xlsx", &bytes)).unwrap();
    let e = views::layout(&d.studio, &info.id, None).unwrap_err();
    // No password opens it here, so the page does not ask for one.
    assert_eq!(e.code, "password_unsupported");
}

#[test]
fn tabs_have_their_state_and_colour() {
    let d = Desk::new();
    let (id, version) = d.show("a.xlsx", &book(5, "old"));
    let tabs = views::tabs(&d.studio, &id).unwrap();
    assert_eq!(tabs.file_version, version);
    let json = serde_json::to_value(&tabs.sheets).unwrap();
    let want = serde_json::json!([
        { "name": "Data", "state": "visible", "tabColor": "FF8000", "chart": false },
        { "name": "Other", "state": "hidden", "tabColor": null, "chart": false },
    ]);
    assert_eq!(json, want);
}

/// The page shows such cells, and reads the layout again.
#[test]
fn cells_of_another_version_are_marked() {
    let d = Desk::new();
    let (id, version) = d.show("a.xlsx", &book(5, "old"));
    let version = Version::from(version);
    let tile = |v: Option<&Version>| {
        let area = crate::views::Area {
            row: 0,
            col: 0,
            rows: 10,
            cols: 5,
        };
        views::tile(&d.studio, &id, None, area, Locale::EnUs, v).unwrap()
    };
    assert_eq!(tile(Some(&version)), tile(None));
    d.put("a.xlsx", &book(50, "new"));
    let mut now = tile(None);
    assert_ne!(tile(Some(&version)), now);
    mark_other_version(&mut now);
    assert_eq!(tile(Some(&version)), now);
}

/// The rest of a large sheet comes as an event, found again by the file's id.
#[test]
fn the_rest_of_a_large_sheet_is_announced() {
    let d = Desk::new();
    let info = d.studio.files.add(&d.put("a.xlsx", &book(60_000, "old")));
    let id = info.unwrap().id;
    let head = views::layout(&d.studio, &id, None).unwrap();
    assert!(!head.complete);
    let event = d.signals.events.recv_timeout(Duration::from_secs(60));
    let Ok(SessionEvent::SheetReady { path, layout, .. }) = event else {
        panic!("no word of the whole sheet");
    };
    assert_eq!(d.studio.files.id_of(&path), Some(id));
    assert!(layout.unwrap().complete);
}

#[test]
fn errors_have_the_shape_the_page_reads() {
    let e = StudioError::from(amba_office_session::SessionError::conflict(
        Some(Version::from("1:2")),
        "why",
    ));
    let json = serde_json::to_value(e).unwrap();
    assert_eq!(json["kind"], "conflict");
    assert_eq!(json["currentVersion"], "1:2");
}

#[test]
fn the_window_waits_for_the_page_and_for_writes() {
    let w = Writes::default();
    let asked = Instant::now();
    let soon = asked + Duration::from_millis(10);
    let late = asked + CLOSE_AFTER;
    assert_eq!(w.may_close(None, asked, soon), Close::Wait);
    assert_eq!(w.may_close(Some(true), asked, soon), Close::Now);
    assert_eq!(w.may_close(Some(false), asked, late), Close::Stay);
    assert_eq!(w.may_close(None, asked, late), Close::Now);
    // However long a write takes, the window stays for it, and for what the page does next.
    let write = w.begin();
    let much_later = asked + CLOSE_AFTER * 20;
    assert_eq!(w.may_close(None, asked, much_later), Close::Wait);
    assert_eq!(w.may_close(Some(true), asked, much_later), Close::Wait);
    drop(write);
    let end = Instant::now();
    assert_eq!(w.may_close(None, asked, end + CLOSE_AFTER / 2), Close::Wait);
    assert_eq!(w.may_close(None, asked, end + CLOSE_AFTER), Close::Now);
    w.wait(Duration::from_secs(60));
}

#[test]
fn every_font_has_a_name_and_bytes() {
    let faces = fonts::faces();
    assert_eq!(faces.len(), 20);
    let bold = &faces[1];
    assert_eq!(
        (bold.family, bold.weight, bold.italic),
        ("Carlito", 700, false)
    );
    assert!(faces.iter().all(|f| fonts::bytes(f.face).is_ok()));
    assert!(fonts::bytes(20).is_err());
    let licences = fonts::licences();
    assert_eq!(licences.len(), 6);
    assert!(licences.iter().all(|l| l.text.len() > 500));
}

#[test]
fn the_window_shows_only_its_own_page() {
    let own = |u: &str| own_page(&u.parse().unwrap());
    assert!(own("http://localhost:1450/") && own("tauri://localhost/"));
    assert!(!own("https://example.org/") && !own("file:///etc/hosts"));
}

#[test]
fn the_first_language_of_the_list_is_the_persons() {
    let list = "(\n    \"vi-VN\",\n    en\n)\n";
    assert_eq!(first_language(list).as_deref(), Some("vi-VN"));
    assert_eq!(first_language("(\n)\n"), None);
}
