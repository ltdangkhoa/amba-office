use amba_office::numfmt::NumberLocale;
use amba_office_qa::fixtures::{compound, decks, pictures, write};
use amba_office_session::DeckLocale;
use serde_json::{json, Value};

use crate::edits::{save_copy, undo, Written, MAX_PICTURE};
use crate::edits_tests::Desk;
use crate::error::{Kind, OfficeError};
use crate::new_file::new_file;
use crate::newer_copy::copy_as_newer;
use crate::slide_edits::{edit, insert_picture, SlideEdit};
use crate::slides::{self, DeckJob, Paragraph};
use crate::unlock::unlock_file;
use crate::word_tests::{check_saves, open, read, says, Case};
use crate::Result;

/// A deck with a title slide, a section, text on five paragraphs (slide 3), a table (4), a chart
/// (5), a picture and a shape (6), and more text (7).
const DECK: &str = "deck-roundtrip-pptx";
/// The title of each slide.
const TITLE: u32 = 2;
/// The text of slides 3 and 7.
const BODY: u32 = 3;
/// The table, the chart and the picture of slides 4, 5 and 6.
const OBJECT: u32 = 4;

fn ask(edit: Value) -> SlideEdit {
    serde_json::from_value(edit).unwrap()
}

fn change(d: &Desk, id: &str, what: Value, base: &str) -> Result<Written> {
    edit(&d.office, id, ask(what), base)
}

fn para(slide: usize, shape: u32, para: usize) -> Value {
    json!({ "slide": slide, "shapeId": shape, "para": para })
}

fn png() -> Vec<u8> {
    pictures::solid_png([30, 90, 200]).unwrap()
}

/// Every kind of edit: its name, the edit and its answer; `null` stands for anything.
fn kinds() -> Vec<(&'static str, Value, Value)> {
    let shape = |slide: usize| json!({ "slide": slide, "shapeId": OBJECT });
    let data = json!({
        "categories": ["a", "b"], "series": [{ "name": "A", "values": [1.0, null] }],
    });
    let paste = |cut: bool| {
        json!({
            "kind": "paste", "slide": 7, "fromSlide": 6, "shapeIds": [OBJECT], "cut": cut,
            "offset": if cut { Value::Null } else { json!({ "dx": 100_000, "dy": 0 }) },
        })
    };
    vec![
        (
            "add a slide",
            json!({ "kind": "slides", "ops": [{ "kind": "add", "after": 3 }] }),
            json!({ "slideCount": 8, "selected": [4] }),
        ),
        (
            "slides in one step",
            json!({
                "kind": "slides",
                "ops": [
                    { "kind": "duplicate", "slide": 1 },
                    { "kind": "delete", "slide": 1 },
                    { "kind": "move", "slide": 1, "to": 2 },
                ],
            }),
            json!({ "slideCount": 7, "selected": null }),
        ),
        (
            "text",
            json!({ "kind": "text", "at": para(3, TITLE, 0), "text": "Mới\nHai" }),
            json!({ "previous": "Điểm nổi bật", "text": "Mới\nHai", "paragraphs": 2 }),
        ),
        (
            "text in a table",
            json!({
                "kind": "text", "text": "Ô mới",
                "at": { "slide": 4, "shapeId": OBJECT, "cell": [0, 0], "para": 0 },
            }),
            json!({ "previous": null, "text": "Ô mới", "paragraphs": 1 }),
        ),
        (
            "join",
            json!({ "kind": "join", "at": para(3, BODY, 1) }),
            json!({ "previous": "Miền Bắc dẫn đầu", "text": null, "paragraphs": null }),
        ),
        (
            "text box",
            json!({
                "kind": "newText", "slide": 3, "text": "Hộp",
                "spec": { "kind": "textBox", "x": 914_400, "y": 914_400, "cx": 4_064_000, "cy": 457_200 },
            }),
            json!({ "shapeId": null, "text": "Hộp", "paragraphs": 1 }),
        ),
        (
            "format",
            json!({
                "kind": "format", "at": para(3, TITLE, 0), "from": 0, "to": 4,
                "change": { "italic": true, "size": 3300 },
            }),
            json!({}),
        ),
        (
            "levels",
            json!({
                "kind": "levels", "slide": 3, "delta": 1,
                "targets": [{ "shapeId": BODY, "para": 0 }, { "shapeId": BODY, "para": 1 }],
            }),
            json!({}),
        ),
        (
            "notes",
            json!({ "kind": "notes", "slide": 2, "text": "Ghi chú mới" }),
            json!({ "shapeId": null }),
        ),
        (
            "layout",
            json!({ "kind": "layout", "slide": 3, "layout": 3 }),
            json!({ "shapeId": null }),
        ),
        (
            "transform",
            json!({
                "kind": "transform", "shape": shape(6),
                "frame": { "x": 1, "y": 2, "cx": 300_000, "cy": 400_000, "rot": 60_000 },
            }),
            json!({ "shapeId": null }),
        ),
        (
            "reorder",
            json!({ "kind": "reorder", "shape": shape(6), "to": "front" }),
            json!({ "shapeId": null }),
        ),
        (
            "duplicate",
            json!({ "kind": "duplicate", "shape": shape(6) }),
            json!({ "shapeId": null }),
        ),
        (
            "delete",
            json!({ "kind": "delete", "shape": shape(6) }),
            json!({ "shapeId": null }),
        ),
        ("paste", paste(false), json!({ "shapeId": null })),
        ("cut and paste", paste(true), json!({ "shapeId": null })),
        (
            "insert a table",
            json!({ "kind": "insertTable", "slide": 2, "rows": 2, "cols": 3 }),
            json!({ "shapeId": null }),
        ),
        (
            "edit a table",
            json!({
                "kind": "editTable", "shape": shape(4), "action": "row_below", "row": 0, "col": 0,
            }),
            json!({ "shapeId": null }),
        ),
        (
            "insert a chart",
            json!({ "kind": "insertChart", "slide": 2, "chart": "pie", "data": data }),
            json!({ "shapeId": null }),
        ),
        (
            "chart data",
            json!({ "kind": "chartData", "shape": shape(5), "data": data }),
            json!({ "shapeId": null }),
        ),
    ]
}

#[test]
fn every_edit_is_one_change_and_stops_at_a_changed_or_busy_file() {
    let step = |saved: Written| (saved.file_version, saved.revision_id.expect("a change"));
    let mut cases: Vec<Case> = Vec::new();
    for (what, edit_json, answer) in kinds() {
        cases.push((
            what,
            DECK,
            Box::new(move |s, id, base| {
                let done = edit(s, id, ask(edit_json.clone()), base)?;
                says(&done, &answer, what);
                Ok(step(done))
            }),
        ));
    }
    for (what, slide, shape) in [
        ("insert a picture", 2, None),
        ("replace a picture", 6, Some(OBJECT)),
    ] {
        cases.push((
            what,
            DECK,
            Box::new(move |s, id, base| {
                let done = insert_picture(s, id, slide, shape, png(), base)?;
                says(&done, &json!({ "shapeId": null }), what);
                Ok(step(done))
            }),
        ));
    }
    check_saves("a.pptx", &cases);
}

#[test]
fn a_deck_is_shown_by_slides_and_follows_its_edits() {
    let d = Desk::new();
    let (id, _) = open(&d, "deck-pptx", "a.pptx");
    let s = &d.office;
    let deck = slides::layout(s, &id, "vi").unwrap();
    assert_eq!(deck.slide_count as usize, decks::DECK_SLIDES);
    assert_eq!(deck.slides[0].title, decks::slide_title(1));
    assert_eq!(deck.slides[0].notes, decks::SLIDE1_NOTES);
    assert!(deck.slides[decks::HIDDEN_SLIDE - 1].hidden);
    let drawing = |n, version: &str| slides::slide(s, &id, n, version, "vi");
    let first = drawing(0, &deck.file_version).unwrap();
    assert!(amba_office::display::decode(&first).is_ok());
    let none = drawing(deck.slide_count, &deck.file_version).unwrap_err();
    assert_eq!((none.kind, &*none.code), (Kind::Invalid, "no_slide"));

    let notes = json!({ "kind": "notes", "slide": 2, "text": "Ghi chú mới" });
    let done = change(&d, &id, notes, &deck.file_version).unwrap();
    let stale = drawing(0, &deck.file_version).unwrap_err();
    assert_eq!(
        (stale.kind, stale.current_version.as_ref()),
        (Kind::Conflict, Some(&done.file_version))
    );
    let now = slides::layout(s, &id, "").unwrap();
    assert_eq!(now.file_version, done.file_version);
    assert_eq!(now.slides[1].notes, "Ghi chú mới");
    assert_eq!(d.reports(), []);
    write(DECK, &d.dir.path().join("a.pptx")).unwrap().unwrap();
    assert_eq!(d.reports().len(), 1, "another program is noticed");

    s.close(&id);
    assert_eq!(slides::layout(s, &id, "en").unwrap_err().code, "closed");
    assert!(s.watch.turns().is_empty());
}

#[test]
fn a_deck_comes_by_its_first_slides() {
    let d = Desk::new();
    let (id, _) = open(&d, "deck-pptx", "a.pptx");
    let s = &d.office;
    let first = slides::first_slides(s, &id, 2, "vi").unwrap();
    assert_eq!(
        (first.slide_count, first.partial),
        (2, Some(decks::DECK_SLIDES as u32))
    );
    let whole = slides::layout(s, &id, "vi").unwrap();
    assert_eq!(whole.partial, None);
    assert_eq!(whole.slides[..2], first.slides[..]);
    assert_eq!(whole.file_version, first.file_version);
}

#[test]
fn what_the_slide_editor_asks_for() {
    let d = Desk::new();
    let (id, _) = open(&d, DECK, "a.pptx");
    let s = &d.office;
    let layouts = slides::layouts(s, &id).unwrap();
    assert_eq!(layouts.slide_layouts, [1, 4, 2, 5, 5, 5, 2]);
    let chart = slides::chart(s, &id, 5, OBJECT).unwrap();
    assert_eq!(chart.data.categories, ["Q1", "Q2", "Q3", "Q4"]);
    let table = slides::table(s, &id, 4, OBJECT).unwrap();
    assert_eq!(table.cols.len(), 4);
    assert_eq!(slides::table(s, &id, 5, OBJECT).unwrap_err().code, "edit");
    let at = |shape| -> Paragraph { serde_json::from_value(para(3, shape, 0)).unwrap() };
    let format = slides::format(s, &id, at(TITLE), 0, 1).unwrap();
    assert!(format.size > Some(0.0));
    let gone = slides::format(s, &id, at(9_999), 0, 1).unwrap_err();
    assert_eq!((gone.kind, &*gone.code), (Kind::Refused, "notFound"));
}

#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base) = open(&d, DECK, "a.pptx");
    let path = d.dir.path().join("a.pptx");
    let before = read(&path);
    let refused = |what: Value| change(&d, &id, what, &base).unwrap_err();
    let same = json!({ "kind": "text", "at": para(3, TITLE, 0), "text": "Điểm nổi bật" });
    let same = serde_json::to_value(refused(same)).unwrap();
    assert_eq!(
        (&same["kind"], &same["reason"]),
        (&json!("refused"), &json!("noChange"))
    );
    let invalid = |e: OfficeError, code: &str| {
        assert_eq!((e.kind, &*e.code), (Kind::Invalid, code), "{e:?}");
        assert_eq!(e.refusal, None);
    };
    invalid(refused(json!({ "kind": "slides", "ops": [] })), "ops");
    let all = vec![json!({ "kind": "delete", "slide": 1 }); 7];
    invalid(refused(json!({ "kind": "slides", "ops": all })), "edit");
    let e = insert_picture(&d.office, &id, 2, None, b"no".to_vec(), &base).unwrap_err();
    invalid(e, "edit");
    let large = vec![0; MAX_PICTURE + 1];
    for shape in [None, Some(OBJECT)] {
        let e = insert_picture(&d.office, &id, 6, shape, large.clone(), &base).unwrap_err();
        invalid(e, "picture_too_large");
    }
    assert!(read(&path) == before);
}

fn pages(path: &std::path::Path) -> usize {
    let pdf = read(path);
    assert!(pdf.starts_with(b"%PDF-"));
    // A page object, not the "/Type/Pages" tree above it.
    let tag = b"/Type/Page";
    let page = |w: &&[u8]| w.starts_with(tag) && w[tag.len()] != b's';
    pdf.windows(tag.len() + 1).filter(page).count()
}

#[test]
fn a_deck_becomes_a_pdf_of_its_slides_or_notes() {
    let d = Desk::new();
    let (id, _) = open(&d, "deck-pptx", "a.pptx");
    let export = |job: Value, name: &str| {
        let job: DeckJob = serde_json::from_value(job).unwrap();
        let to = d.dir.path().join(name);
        slides::export(&d.office, &id, &job, "vi", &to)
    };
    let done = export(json!({}), "slides").unwrap();
    assert_eq!(
        (&*done.name, done.missing_scripts.len()),
        ("slides.pdf", 0),
        "the ending is added"
    );
    let at = |name: &str| d.dir.path().join(name);
    assert_eq!(pages(&at("slides.pdf")), decks::DECK_SLIDES - 1);
    export(json!({ "notes": true, "slides": [1, 2] }), "notes.pdf").unwrap();
    assert_eq!(pages(&at("notes.pdf")), 2);
    export(json!({ "includeHidden": true }), "all.pdf").unwrap();
    assert_eq!(pages(&at("all.pdf")), decks::DECK_SLIDES);
    let taken = export(json!({}), "slides").unwrap_err();
    assert_eq!(taken.code, "exists");
}

#[test]
fn a_new_deck_has_one_slide_to_type_in() {
    let d = Desk::new();
    let to = d.dir.path().join("New");
    let info = new_file(&d.office, &to, "pptx").unwrap();
    assert_eq!((&*info.name, &*info.format), ("New.pptx", "pptx"));
    let deck = slides::layout(&d.office, &info.id, "en").unwrap();
    assert_eq!(deck.slide_count, 1);
    let title = &deck.slides[0].placeholders[0];
    assert_eq!(title.role, "title");
    let shape: u32 = title.shape.as_ref().unwrap().parse().unwrap();
    let typed = json!({ "kind": "text", "at": para(1, shape, 0), "text": "Tiêu đề" });
    change(&d, &info.id, typed, &deck.file_version).unwrap();
    let deck = slides::layout(&d.office, &info.id, "en").unwrap();
    assert_eq!(deck.slides[0].title, "Tiêu đề");

    let made = read(&d.dir.path().join("New.pptx"));
    let core = amba_office::pptx::test_support::part_text(&made, "docProps/core.xml");
    assert!(
        !core.contains("neutral") && !core.contains("AMBA"),
        "{core}"
    );
    let app = amba_office::pptx::test_support::part_text(&made, "docProps/app.xml");
    assert!(
        app.contains(">amba-office</Application>") && !app.contains("AMBA"),
        "{app}"
    );
    let again = new_file(&d.office, &to, "pptx").unwrap_err();
    assert_eq!(again.code, "exists");
    assert!(read(&d.dir.path().join("New.pptx")) == made);
    let nowhere = new_file(&d.office, &d.dir.path().join("none/New.pptx"), "pptx");
    assert_eq!(nowhere.unwrap_err().code, "write");
}

/// The first text of slide 1 of an older deck: where it is, and what it says.
fn first_text(d: &Desk, id: &str) -> (Value, String) {
    let deck = slides::layout(&d.office, id, "en").unwrap();
    let line = deck.texts.iter().find(|t| t.shape_para.is_some()).unwrap();
    let shape: u32 = line.shape.parse().unwrap();
    let at = para(1, shape, line.shape_para.unwrap() as usize);
    (at, line.text.clone())
}

#[test]
fn an_older_deck_is_edited_in_its_own_format_and_copied_as_a_newer_one() {
    let d = Desk::new();
    let (id, base) = open(&d, "bin-ppt-slides", "a.ppt");
    let path = d.dir.path().join("a.ppt");
    let before = read(&path);
    let to = |name: &str| d.dir.path().join(name);
    let copy = copy_as_newer(&d.office, &id, &to("b"), false).unwrap();
    assert_eq!((&*copy.name, &*copy.format), ("b.pptx", "pptx"));
    assert!(read(&to("b.pptx")).starts_with(b"PK"));

    let (at, said) = first_text(&d, &id);
    assert_eq!(said, "Báo cáo quý");
    let typed = json!({ "kind": "text", "at": at, "text": "Báo cáo năm" });
    let typed = change(&d, &id, typed, &base).unwrap();
    assert!(read(&path).starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    assert_eq!(first_text(&d, &id).1, "Báo cáo năm");
    assert_eq!(first_text(&d, &copy.id).1, "Báo cáo quý");
    let changed = typed.revision_id.unwrap();
    let back = undo(&d.office, &id, &changed, &typed.file_version).unwrap();
    assert!(read(&path) == before);

    // What the older format cannot hold is refused; the copy takes it.
    let table = || json!({ "kind": "insertTable", "slide": 1, "rows": 2, "cols": 2 });
    let e = change(&d, &id, table(), &back.file_version).unwrap_err();
    assert_eq!((e.kind, &*e.code), (Kind::Invalid, "ppt_shape_unsupported"));
    assert!(read(&path) == before);
    let base = slides::layout(&d.office, &copy.id, "en").unwrap();
    change(&d, &copy.id, table(), &base.file_version).unwrap();
    let same = save_copy(&d.office, &id, &to("c.ppt")).unwrap();
    assert_eq!(same.name, "c.ppt");
    assert!(read(&to("c.ppt")) == before);
}

#[test]
fn an_older_deck_with_a_password_keeps_it() {
    let d = Desk::new();
    let (id, base) = open(&d, "bin-ppt-crypto", "a.ppt");
    let locked = slides::layout(&d.office, &id, "en").unwrap_err();
    assert_eq!((locked.kind, &*locked.code), (Kind::Invalid, "password"));
    unlock_file(&d.office, &id, &compound::QA_PASSWORD.into(), 0).unwrap();
    let (at, _) = first_text(&d, &id);
    let typed = json!({ "kind": "text", "at": at, "text": "Báo cáo năm" });
    change(&d, &id, typed, &base).unwrap();
    let locked = amba_office::offcrypto::lock_of(&read(&d.dir.path().join("a.ppt")));
    assert!(locked.is_some());
    let to = d.dir.path().join("b.pptx");
    let e = copy_as_newer(&d.office, &id, &to, false).unwrap_err();
    assert_eq!(e.code, "crypto_copy_unprotected");
    let copy = copy_as_newer(&d.office, &id, &to, true).unwrap();
    assert_eq!(first_text(&d, &copy.id).1, "Báo cáo năm");
}

/// The page says the language and the signs of its person, or nothing at all.
#[test]
fn a_reader_is_a_language_and_the_signs_beside_it() {
    let read = |json: &str| serde_json::from_str::<slides::Reader>(json).unwrap();
    let reader = read(
        r#"{"language":"en","numbers":{"decimal":",","group":".","dateOrder":"dmy","dateSep":"/"}}"#,
    );
    let locale = DeckLocale::from(&reader);
    assert_eq!(locale.language, "en");
    assert_eq!(locale.numbers, Some(NumberLocale::VI_VN));
    assert_eq!(DeckLocale::from(&read("{}")).numbers, None);
}
