//! The limits an app sets on the files it shows, as the page reads them.

use std::time::Duration;

use amba_office_session::Limits;
use serde_json::json;

use crate::edits_tests::{book, Desk};
use crate::{store, views, Builder, Kind};

fn shown(builder: Builder) -> Limits {
    builder.shown
}

#[test]
fn an_app_that_says_nothing_has_the_limits_there_were() {
    assert_eq!(shown(Builder::new()), Limits::default());
    // They are lowered, never raised.
    let raised = Builder::new().max_file_bytes(u64::MAX);
    assert_eq!(shown(raised), Limits::default());
    let l = shown(
        Builder::new()
            .max_file_bytes(1_000)
            .max_document_xml_bytes(2_000)
            .max_pages(30)
            .max_slides(40)
            .read_time(Duration::from_secs(5)),
    );
    let files = [
        l.workbook_bytes,
        l.csv_bytes,
        l.document_bytes,
        l.deck_bytes,
    ];
    assert_eq!(files, [1_000; 4]);
    assert_eq!(l.document_xml_bytes, Some(2_000));
    assert_eq!((l.document_pages, l.deck_slides), (Some(30), Some(40)));
    assert_eq!(l.read_time, Some(Duration::from_secs(5)));
}

#[test]
fn a_refusal_says_its_numbers() {
    let bytes = book(3, "a");
    let small = shown(Builder::new().max_file_bytes(100));
    let d = Desk::showing(store::Limits::default(), small);
    let info = d.office.files.add(&d.put("a.xlsx", &bytes)).unwrap();
    let e = views::layout(&d.office, &info.id, None).unwrap_err();
    assert_eq!((e.kind, &*e.code), (Kind::Invalid, "too_large"));
    let sent = serde_json::to_value(&e).unwrap();
    let numbers = json!({ "max": "100", "found": bytes.len().to_string() });
    assert_eq!(sent["params"], numbers);
}

#[test]
fn a_read_that_takes_too_long_says_so_and_a_closed_file_is_not_read_on() {
    let short = shown(Builder::new().read_time(Duration::ZERO));
    let d = Desk::showing(store::Limits::default(), short);
    let info = d.office.files.add(&d.put("a.xlsx", &book(3, "a"))).unwrap();
    let e = views::layout(&d.office, &info.id, None).unwrap_err();
    assert_eq!((e.kind, &*e.code), (Kind::Invalid, "read_timeout"));

    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &book(200_000, "a"));
    let t = d.office.files.target(&id).unwrap();
    std::thread::scope(|s| {
        let read = s.spawn(|| {
            d.office
                .session
                .whole_layout(&t, amba_office_session::SheetRef::First)
        });
        d.office.close(&id);
        // Ended, or done before the file was closed: never an error of another kind.
        let ended = read.join().unwrap();
        assert!(matches!(
            ended,
            Ok(_) | Err(amba_office_session::SessionError::Cancelled)
        ));
    });
}
