//! Slide decks through the session: every kind of write leaves one revision whose undo gives the
//! same bytes back, and writes nothing when the file is stale, busy, changed from outside or the
//! disk is full.

use amba_office::edit_pptx::{edit_pptx_bytes, edit_with};
use amba_office::offcrypto::{lock_new, Method};
use amba_office::ppt::test_writer::sample;
use amba_office::pptx::apply::Inputs;
use amba_office::pptx::neutral::template_bytes;
use amba_office::pptx::ops::parse_ops;
use amba_office::pptx::para_edit::paragraph_text;
use amba_office::pptx::test_support::{inspect, part_text, png};
use serde_json::{json, Value};

use crate::atomic::fault;
use crate::deck::package_of;
use crate::deck_objects::{ChartData, ChartSeries, SlideObjectEdit, TABLE_ACTIONS};
use crate::deck_slides::{apply_slide_ops, SlideEditOp};
use crate::deck_text::{
    is_text_refusal, FormatChange, LevelTarget, NewTextSpec, TextOp, TextTarget,
};
use crate::test_store::{refusal, Desk};
use crate::{
    check_deck_edit, lock, unlock, Actor, DeckOptions, DeckOutcome, DocKind, EditedDeck, Hash,
    Holder, Limits, OpenError, Precondition, Recorded, SessionError, SessionEvent, Stage, Target,
    WriteMeta,
};

const CFB: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];

type Written = Result<DeckOutcome, SessionError>;
type Write = Box<dyn Fn(&Desk, &Precondition) -> Written>;

fn show() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "slides")
}

fn agent() -> Actor {
    Actor::agent("agent", Some("run-1".into()))
}

/// Slide 1 with a title and text, 2 with a picture, a table and a chart, 3 with a title.
fn deck() -> Vec<u8> {
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title and Content", "title": "Kết quả", "body": ["Một", "Hai"], "notes": "n1" },
        { "op": "add_slide", "layout": "Title Only", "title": "Hình" },
        { "op": "add_slide", "layout": "Title Only", "title": "Cuối" },
        { "op": "add_picture", "slide": 2, "image": "a.png", "x": 100000, "y": 200000, "cx": 2000000, "cy": 1000000 },
        { "op": "add_table", "slide": 2, "rows": [["a", "b"], ["c", "d"]], "centered": true },
        { "op": "add_chart", "slide": 2, "type": "column", "categories": ["x", "y"], "series": [{ "name": "A", "values": [1, 2] }], "centered": true }
    ]))
    .unwrap();
    let media = [("a.png".to_string(), png())];
    let inputs = Inputs {
        media: &media,
        limit: None,
    };
    edit_pptx_bytes(&template_bytes().unwrap(), &ops, &inputs, true)
        .unwrap()
        .bytes
}

/// The id of the `n`th shape of `kind` on slide `slide`.
fn id_of(bytes: &[u8], slide: usize, kind: &str, n: usize) -> u32 {
    let info = inspect(bytes);
    let shapes = info["slides"][slide - 1]["shapes"].as_array().unwrap();
    let mut of_kind = shapes.iter().filter(|s| kind == "any" || s["kind"] == kind);
    let found = of_kind
        .nth(n)
        .unwrap_or_else(|| panic!("{kind}: {shapes:?}"));
    found["id"].as_u64().unwrap() as u32
}

fn data(n: usize) -> ChartData {
    ChartData {
        categories: (0..n).map(|i| format!("Q{i}")).collect(),
        series: vec![ChartSeries {
            name: "A".into(),
            values: (0..n).map(|i| Some(i as f64)).collect(),
        }],
    }
}

fn object(edit: SlideObjectEdit) -> Write {
    Box::new(move |d, base| {
        // Not the picture that is in the deck.
        let other = [png(), vec![0]].concat();
        let plan = edit.clone().plan(|name| Ok((name.into(), other)))?;
        let out = d
            .session
            .edit_slide_object(&d.target, &plan, base, &show())?;
        Ok(out.deck)
    })
}

fn slides(op: SlideEditOp) -> Write {
    let ops = [op];
    Box::new(move |d, base| {
        let out = d.session.edit_slides(&d.target, &ops, base, &show())?;
        Ok(out.deck)
    })
}

fn title(d: &Desk) -> TextTarget {
    TextTarget::shape(1, id_of(&d.original, 1, "any", 0), 0)
}

/// Every kind of write, by name, each a real change of [`deck`].
fn writes() -> Vec<(String, Write)> {
    let bytes = deck();
    let picture = id_of(&bytes, 2, "picture", 0);
    let table = id_of(&bytes, 2, "table", 0);
    let chart = id_of(&bytes, 2, "chart", 0);
    let body = id_of(&bytes, 1, "any", 1);
    let mut all: Vec<(String, Write)> = Vec::new();
    let mut add = |name: &str, w: Write| all.push((name.into(), w));

    add("add", slides(SlideEditOp::Add { after: 1 }));
    add("copy", slides(SlideEditOp::Duplicate { slide: 1 }));
    add("delete", slides(SlideEditOp::Delete { slide: 1 }));
    add("move", slides(SlideEditOp::Move { slide: 1, to: 2 }));

    add(
        "text",
        Box::new(|d, base| {
            let (at, op) = (title(d), TextOp::Replace("Mới"));
            let out = d
                .session
                .edit_slide_text(&d.target, &at, op, base, &show())?;
            Ok(out.deck)
        }),
    );
    add(
        "join",
        Box::new(move |d, base| {
            let (at, op) = (TextTarget::shape(1, body, 0), TextOp::JoinNext);
            let out = d
                .session
                .edit_slide_text(&d.target, &at, op, base, &show())?;
            Ok(out.deck)
        }),
    );
    add(
        "format",
        Box::new(|d, base| {
            let change = FormatChange {
                italic: Some(true),
                size: Some(3300),
                ..FormatChange::default()
            };
            d.session
                .format_slide_text(&d.target, &title(d), (0, 3), &change, base, &show())
        }),
    );
    add(
        "level",
        Box::new(move |d, base| {
            let at = |para| LevelTarget {
                shape_id: body,
                cell: None,
                para,
            };
            d.session
                .shift_slide_levels(&d.target, 1, &[at(0), at(1)], 1, base, &show())
        }),
    );
    add(
        "text box",
        Box::new(|d, base| {
            let spec = NewTextSpec::TextBox {
                x: 914_400,
                y: 914_400,
                cx: 4_064_000,
                cy: 457_200,
            };
            let out = d
                .session
                .add_slide_text(&d.target, 3, &spec, "Hộp", base, &show())?;
            Ok(out.deck)
        }),
    );

    let on_picture = |shape_id| {
        [
            SlideObjectEdit::ReplaceImage {
                slide: 2,
                shape_id,
                image_path: "b.png".into(),
            },
            SlideObjectEdit::DeleteShape { slide: 2, shape_id },
            SlideObjectEdit::Transform {
                slide: 2,
                shape_id,
                x: 1,
                y: 2,
                cx: 300_000,
                cy: 400_000,
                rot: 60_000,
            },
            SlideObjectEdit::Duplicate { slide: 2, shape_id },
            SlideObjectEdit::Reorder {
                slide: 2,
                shape_id,
                to: "back".into(),
            },
        ]
    };
    let paste = |cut| SlideObjectEdit::Paste {
        slide: 3,
        from_slide: 2,
        shape_ids: vec![picture],
        cut,
        dx: None,
        dy: None,
    };
    let mut objects = vec![
        SlideObjectEdit::Notes {
            slide: 1,
            text: "Ghi chú".into(),
        },
        SlideObjectEdit::Layout {
            slide: 3,
            layout: 2,
        },
        SlideObjectEdit::InsertPicture {
            slide: 3,
            image_path: "b.png".into(),
        },
        SlideObjectEdit::InsertTable {
            slide: 3,
            rows: 2,
            cols: 3,
        },
        SlideObjectEdit::InsertChart {
            slide: 3,
            kind: "pie".into(),
            data: data(3),
        },
        SlideObjectEdit::SetChartData {
            slide: 2,
            shape_id: chart,
            data: data(4),
        },
        paste(false),
        paste(true),
    ];
    objects.extend(on_picture(picture));
    objects.extend(TABLE_ACTIONS.map(|action| SlideObjectEdit::Table {
        slide: 2,
        shape_id: table,
        action: action.into(),
        row: 0,
        col: 1,
    }));
    for edit in objects {
        add(&format!("{edit:?}"), object(edit.clone()));
    }
    all
}

/// `n` revisions that lead without a gap from the first content to the file, nothing left in the
/// folder, and an end to every announced write.
fn check(d: &Desk, n: usize, what: &str) {
    let kept = d.host.kept.lock().unwrap();
    assert_eq!(kept.len(), n, "{what}: revisions");
    let mut at = Hash::of(&d.original);
    for k in &*kept {
        assert_eq!(k.info.kind, DocKind::Deck);
        assert_eq!(k.info.before_hash, at);
        at = k.info.after_hash.unwrap();
    }
    assert_eq!(at, Hash::of(&d.bytes()), "{what}: the last one is the file");
    let name = d.path.file_name().unwrap().to_str().unwrap();
    assert_eq!(d.names(), [name], "{what}");
    let told = d.host.told();
    let count = |what| told.iter().filter(|t| **t == what).count();
    assert_eq!(count("intent"), count("written") + count("dropped"));
}

fn now(d: &Desk) -> Precondition {
    Precondition::Version(d.version())
}

fn undo(d: &Desk, out: &DeckOutcome) {
    let rev = out.write.recorded.revision().expect("a revision");
    d.session
        .undo(&d.target, rev, &d.version(), &show())
        .unwrap();
}

#[test]
fn every_write_is_one_step_and_undone_byte_for_byte() {
    for (name, write) in writes() {
        let d = Desk::new("a.pptx", deck());
        let out = write(&d, &now(&d)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(d.bytes() != d.original, "{name}");
        assert_eq!(out.write.version, Some(d.version()), "{name}");
        assert!(out.report.gate.ok && !out.report.applied.is_empty());
        check(&d, 1, &name);
        undo(&d, &out);
        assert!(d.bytes() == d.original, "{name}: byte for byte");
        check(&d, 2, &name);
    }
}

/// Notes typed as plain text keep the formats they have in the file.
#[test]
fn typed_notes_keep_their_formats() {
    let runs = json!([{ "runs": ["Nói ", { "text": "chậm", "bold": true }] }, "Hết"]);
    let ops = parse_ops(&json!([{ "op": "set_notes", "slide": 1, "text": runs }])).unwrap();
    let made = edit_pptx_bytes(&deck(), &ops, &Inputs::default(), false).unwrap();
    let d = Desk::new("a.pptx", made.bytes);
    let notes = |text: &str| {
        let text = text.into();
        object(SlideObjectEdit::Notes { slide: 1, text })(&d, &now(&d)).unwrap()
    };
    let out = notes("Mở\r\nNói chậm\r\nHết nhé");
    let xml = part_text(&d.bytes(), "ppt/notesSlides/notesSlide1.xml");
    let bold = xml.split("<a:r>").find(|r| r.contains(r#"b="1""#));
    assert!(bold.is_some_and(|r| r.contains("<a:t>chậm</a:t>")), "{xml}");
    assert_eq!(
        inspect(&d.bytes())["slides"][0]["notes"],
        "Mở\nNói chậm\nHết nhé"
    );
    undo(&d, &out);
    assert!(d.bytes() == d.original);
}

#[test]
fn no_write_goes_over_a_change_from_outside() {
    let deck = deck();
    // One byte longer than the file it replaces. A deck made anew holds the time and can be that
    // byte longer itself; where the clock has coarse steps the two then have one version.
    let mut foreign = deck.clone();
    foreign.extend_from_slice(b" ");
    for (name, write) in writes() {
        // Before the write is asked for.
        let d = Desk::new("a.pptx", deck.clone());
        let seen = now(&d);
        std::fs::write(&d.path, &foreign).unwrap();
        let stale = write(&d, &seen);
        assert!(
            matches!(stale, Err(SessionError::Conflict { .. })),
            "{name}: {stale:?}"
        );
        assert!(d.bytes() == foreign && d.host.kept.lock().unwrap().is_empty());

        // Between the check and the rename.
        let d = Desk::new("a.pptx", deck.clone());
        let (path, theirs) = (d.path.clone(), foreign.clone());
        fault::on_rename(move || std::fs::write(path, theirs).unwrap());
        let late = write(&d, &now(&d));
        assert!(
            matches!(late, Err(SessionError::Conflict { .. })),
            "{name}: {late:?}"
        );
        assert!(d.bytes() == foreign, "{name}");
        assert!(d.host.kept.lock().unwrap().is_empty(), "{name}");
    }
}

#[test]
fn a_busy_file_and_a_full_disk_leave_the_deck_whole() {
    for (name, write) in writes() {
        let limits = Limits::default().with_owner_wait(std::time::Duration::ZERO);
        let d = Desk::with("a.pptx", deck(), limits);
        d.host.on_check(|_, _| Err(Holder::named("an agent")));
        let claimed = write(&d, &now(&d));
        assert!(
            matches!(claimed, Err(SessionError::Busy { .. })),
            "{name}: {claimed:?}"
        );
        d.host.on_check(|_, _| Ok(()));
        let path = d.path.clone();
        let (held, is_held) = std::sync::mpsc::channel();
        let (free, freed) = std::sync::mpsc::channel::<()>();
        let other = std::thread::spawn(move || {
            let _lock = lock::lock(&path).unwrap();
            held.send(()).unwrap();
            let _ = freed.recv();
        });
        is_held.recv().unwrap();
        let locked = write(&d, &now(&d));
        assert!(
            matches!(locked, Err(SessionError::Busy { .. })),
            "{name}: {locked:?}"
        );
        drop(free);
        other.join().unwrap();

        fault::fill_disk();
        let full = write(&d, &now(&d));
        assert!(
            matches!(
                full,
                Err(SessionError::Failed {
                    stage: Stage::Write,
                    ..
                })
            ),
            "{name}: {full:?}"
        );
        assert!(d.bytes() == d.original, "{name}");
        check(&d, 0, &name);
        write(&d, &now(&d)).unwrap();
        check(&d, 1, &name);
    }
}

/// A move that puts the slide back where it is, a shape that stays in its place.
#[test]
fn a_write_that_changes_nothing_is_no_step() {
    let picture = id_of(&deck(), 2, "picture", 0);
    let stay = object(SlideObjectEdit::Transform {
        slide: 2,
        shape_id: picture,
        x: 100_000,
        y: 200_000,
        cx: 2_000_000,
        cy: 1_000_000,
        rot: 0,
    });
    let d = Desk::new("a.pptx", deck());
    match stay(&d, &now(&d)) {
        Ok(out) => {
            assert_eq!(out.write.recorded, Recorded::Unchanged);
            assert_eq!(out.write.version, Some(d.version()));
        }
        // The engine may refuse it instead.
        Err(e) => assert!(matches!(e, SessionError::Invalid { .. }), "{e:?}"),
    }
    let same = |package: &[u8]| {
        Ok(EditedDeck {
            bytes: package.to_vec(),
            ..EditedDeck::default()
        })
    };
    let o = DeckOptions::default;
    let out = d
        .session
        .edit_deck(&d.target, &now(&d), o(), &show(), same)
        .unwrap();
    assert_eq!(out.write.recorded, Recorded::Unchanged);
    assert_eq!(out.write.bytes_written, 0);
    assert!(d.bytes() == d.original);
    check(&d, 0, "unchanged");

    // A `.ppt` would be written in other bytes.
    let d = Desk::new("a.ppt", sample(true));
    let out = d
        .session
        .edit_deck(&d.target, &now(&d), o(), &show(), same)
        .unwrap();
    assert_eq!(out.write.recorded, Recorded::Unchanged);
    assert!(d.bytes() == d.original);
}

/// The first shape with text of slide 1 of the `.ppt` `bytes`.
fn ppt_title(d: &Desk) -> (Vec<u8>, u32) {
    let package = package_of(&d.path, d.bytes()).unwrap();
    let id = id_of(&package, 1, "any", 0);
    (package, id)
}

#[test]
fn a_ppt_stays_a_ppt_and_keeps_its_password() {
    let password = "session-deck-1";
    let locked = lock_new(&sample(true), Method::CryptoApi, password).unwrap();
    for (bytes, protected) in [(sample(true), false), (locked, true)] {
        let d = Desk::new("a.ppt", bytes);
        let type_in = |id| {
            let (at, op) = (TextTarget::shape(1, id, 0), TextOp::Replace("Tiếng Việt"));
            d.session
                .edit_slide_text(&d.target, &at, op, &now(&d), &show())
        };
        if protected {
            let refused = type_in(1);
            assert!(
                matches!(refused, Err(SessionError::Open(OpenError::Locked(_)))),
                "{refused:?}"
            );
            assert!(d.bytes() == d.original);
            unlock::try_password(&d.bytes(), password).unwrap();
        }
        let (_, id) = ppt_title(&d);
        let out = type_in(id).unwrap();
        assert!(d.bytes().starts_with(&CFB));
        assert_eq!(unlock::is_protected(&d.bytes()), protected);
        assert_eq!(
            paragraph_text(&ppt_title(&d).0, 1, id, 0).unwrap(),
            "Tiếng Việt"
        );
        undo(&d, &out.deck);
        assert!(d.bytes() == d.original, "byte for byte");
        check(&d, 2, "ppt");

        let table = SlideObjectEdit::InsertTable {
            slide: 1,
            rows: 1,
            cols: 1,
        };
        let (code, text) = refusal(object(table)(&d, &now(&d)));
        assert_eq!(code, "ppt_shape_unsupported");
        assert!(text.starts_with("ppt_shape_unsupported: 1x1 table inserted on slide 1 cannot"));
        let gone = SlideObjectEdit::DeleteShape {
            slide: 1,
            shape_id: id,
        };
        let (code, _) = refusal(object(gone)(&d, &now(&d)));
        assert!(
            code.starts_with("ppt_") && code.ends_with("_unsupported"),
            "{code}"
        );
        assert!(d.bytes() == d.original);
    }
}

/// What the edit did not declare stops the write, as do limits and wrong files.
#[test]
fn refused_edits_change_nothing() {
    let d = Desk::new("a.pptx", deck());
    let edit = |f: &dyn Fn(&[u8]) -> Result<EditedDeck, SessionError>| {
        let o = DeckOptions::default();
        d.session
            .edit_deck(&d.target, &Precondition::Any, o, &show(), f)
    };
    let sneaky = |input: &[u8]| {
        let notes = parse_ops(&json!([{ "op": "set_notes", "slide": 1, "text": "x" }])).unwrap();
        let mut e: EditedDeck = edit_with(input, &notes, &Inputs::default(), false, |_| Ok(()))
            .unwrap()
            .into();
        e.scope = Default::default();
        Ok(e)
    };
    let (code, text) = refusal(edit(&sneaky));
    assert_eq!(code, "verification");
    assert!(text.starts_with("verification failed, nothing was written: "));
    let nested = edit(&|input| {
        let t = Target::without_revisions(d.dir.path().join("b.pptx"));
        d.session
            .replace(&t, input.to_vec(), &Precondition::MustNotExist, &show())?;
        unreachable!()
    });
    assert!(matches!(
        nested,
        Err(SessionError::Failed {
            stage: Stage::Lock,
            ..
        })
    ));
    let missing = TextTarget::shape(1, 9_999, 0);
    let op = TextOp::Replace("x");
    let refused = d
        .session
        .edit_slide_text(&d.target, &missing, op, &now(&d), &show());
    let (code, _) = refusal(refused);
    assert_eq!(code, "notFound");
    assert!(is_text_refusal(&code));
    assert!(!is_text_refusal("edit") && !is_text_refusal("ppt_shape_unsupported"));
    let all = [1, 1, 1].map(|slide| SlideEditOp::Delete { slide });
    let (code, text) = refusal(d.session.edit_slides(&d.target, &all, &now(&d), &show()));
    assert_eq!(code, "edit");
    assert!(text.contains("at least one slide"), "{text}");
    assert_eq!(
        refusal(d.session.edit_slides(&d.target, &[], &now(&d), &show())).0,
        "ops"
    );
    let other = Target::new(d.dir.path().join("a.txt"), "a.txt");
    let o = DeckOptions::default();
    let bad = d
        .session
        .edit_deck(&other, &Precondition::Any, o, &show(), |_| unreachable!());
    assert_eq!(refusal(bad).0, "unsupported_type");
    assert!(d.bytes() == d.original);
    check(&d, 0, "refused");

    let small = Desk::with("a.pptx", deck(), Limits::default().with_deck_bytes(10));
    let refused = slides(SlideEditOp::Delete { slide: 1 })(&small, &now(&small));
    assert_eq!(refusal(refused).0, "too_large");
}

/// A deck made from another one, and the rehearsal that writes nothing.
#[test]
fn a_deck_starts_from_another_one() {
    let d = Desk::new("a.pptx", deck());
    let ops: Value = json!([{ "op": "set_notes", "slide": 1, "text": "bản mới" }]);
    let ops = parse_ops(&ops).unwrap();
    let edit = |input: &[u8]| {
        edit_pptx_bytes(input, &ops, &Inputs::default(), false)
            .map(EditedDeck::from)
            .map_err(|m| SessionError::invalid("edit", m))
    };
    let report = check_deck_edit(&d.path, &d.original, edit).unwrap();
    assert!(report.gate.ok && report.applied.len() == 1);
    check(&d, 0, "rehearsal");

    let (who, new) = (agent(), Target::new(d.dir.path().join("b.pptx"), "b.pptx"));
    let meta = WriteMeta::new(&who, "make");
    let make = |t: &Target, from: &[u8], base: &Precondition| {
        let places = amba_office::activity::intent_pptx(&ops);
        let o = DeckOptions::default().with_places(places);
        d.session.write_deck_from(t, from, base, o, &meta, edit)
    };
    let out = make(&new, &d.original, &Precondition::MustNotExist).unwrap();
    assert_eq!(out.write.recorded, Recorded::NewFile);
    let again = make(&new, &d.original, &Precondition::MustNotExist);
    assert!(matches!(again, Err(SessionError::Conflict { .. })));
    let over = make(&d.target, &deck(), &Precondition::Any).unwrap();
    assert!(over.write.recorded.revision().is_some());
    let events = d.host.events.lock().unwrap().clone();
    let named = |e: &SessionEvent| match e {
        SessionEvent::Intent { places, .. } | SessionEvent::Written { places, .. } => {
            !places.targets.is_empty()
        }
        _ => true,
    };
    assert!(events.iter().all(named), "{events:?}");
    let ppt = Target::new(d.dir.path().join("c.ppt"), "c.ppt");
    let refused = make(&ppt, &d.original, &Precondition::Any);
    assert_eq!(refusal(refused).0, "unsupported_type");
    let refused = make(&new, &sample(false), &Precondition::Any);
    assert_eq!(refusal(refused).0, "unsupported_type");
}

/// The title, author and program of the template do not come along unless they are kept.
#[test]
fn a_new_deck_has_the_title_and_author_it_is_given() {
    use amba_office::pptx::test_support::part_text;
    let d = Desk::new("a.pptx", deck());
    let core = |bytes: &[u8]| part_text(bytes, "docProps/core.xml");
    let app = |bytes: &[u8]| part_text(bytes, "docProps/app.xml");
    let ours = ">amba-office</Application>";
    let make = |name: &str, o: DeckOptions| {
        let t = Target::new(d.dir.path().join(name), name);
        let new = Precondition::MustNotExist;
        let add = |input: &[u8]| {
            let made = apply_slide_ops(input, &[SlideEditOp::Add { after: 0 }]);
            made.map(|e| e.deck)
                .map_err(|m| SessionError::invalid("edit", m))
        };
        let out = d
            .session
            .write_deck_from(&t, &d.original, &new, o, &show(), add)
            .unwrap();
        assert!(out.report.gate.ok);
        std::fs::read(&t.path).unwrap()
    };
    let kept = make("b.pptx", DeckOptions::default());
    assert_eq!(core(&kept), core(&d.original));
    assert_eq!(app(&kept), app(&d.original));
    assert!(!app(&kept).contains(ours));
    let named = DeckOptions::default().with_title_and_author("Quý 1", "Lan");
    let named = core(&make("c.pptx", named));
    assert!(named.contains(">Quý 1</dc:title>") && named.contains(">Lan</dc:creator>"));
    let empty = DeckOptions::default().with_title_and_author("", "");
    let empty = make("e.pptx", empty);
    assert!(app(&empty).contains(ours), "{}", app(&empty));
    let of_template = core(&d.original);
    for tag in ["title", "creator"] {
        let text = |xml: &str| {
            let after = xml.split(&format!("<dc:{tag}>")).nth(1);
            after
                .and_then(|x| x.split('<').next())
                .unwrap_or("")
                .to_string()
        };
        assert!(!text(&of_template).is_empty(), "{tag}");
        assert_eq!(text(&core(&empty)), "", "{tag}");
    }
}

#[test]
fn what_a_slide_editor_reads() {
    let d = Desk::new("a.pptx", deck());
    let t = &d.target;
    let layouts = d.session.slide_layouts(t).unwrap();
    assert_eq!(layouts.slide_layouts.len(), 3);
    assert!(layouts.slide_layouts.iter().all(|n| *n > 0));
    let chart = id_of(&d.original, 2, "chart", 0);
    let read = d.session.slide_chart(t, 2, chart).unwrap();
    assert!(read.editable);
    assert_eq!(read.data.categories, ["x", "y"]);
    assert_eq!(read.data.series[0].values, [Some(1.0), Some(2.0)]);
    let table = id_of(&d.original, 2, "table", 0);
    let grid = d.session.slide_table(t, 2, table).unwrap();
    assert_eq!((grid.cols.len(), grid.rows.len()), (2, 2));
    assert_eq!(refusal(d.session.slide_table(t, 2, chart)).0, "edit");
    assert_eq!(refusal(d.session.slide_chart(t, 2, table)).0, "edit");
    let at = title(&d);
    assert!(d.session.slide_format(t, &at, (0, 1)).unwrap().size > Some(0.0));
    check(&d, 0, "reads");
}

#[path = "deck_motion_tests.rs"]
mod motion;

#[path = "deck_action_tests.rs"]
mod actions;
