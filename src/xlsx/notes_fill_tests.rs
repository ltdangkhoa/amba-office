//! A sheet filled at once is the sheet filled one by one.

use super::super::Workbook;
use super::*;

fn book() -> (Workbook, String) {
    let mut wb = Workbook::open(crate::xlsx::test_support::small_book()).unwrap();
    let part = wb.sheet_part("Data").unwrap();
    (wb, part)
}

#[test]
fn filled_at_once_is_filled_one_by_one() {
    let place = |s: &str| LinkTarget::Location(s.into());
    let url = |s: &str| LinkTarget::Url(s.into());
    let links: Vec<Link> = vec![
        (0, 0, url("https://example.org/a"), None),
        (0, 1, place("A5"), Some("Tới A5".into())),
        (2, 0, url("https://example.org/b?x=1&y=2"), Some(" ".into())),
        (3, 0, url("https://example.org/a"), None),
    ];
    let note = |r, c, a: &str, t: &str| -> Note { (r, c, a.into(), t.into()) };
    let notes = [
        note(0, 0, "An", "một"),
        note(1, 1, "Binh", "hai\nba"),
        note(1, 1, "Chi", "bốn"),
        note(5, 0, "An", " năm "),
    ];
    let (mut all, part) = book();
    all.fill_notes(&part, &notes.iter().collect::<Vec<_>>())
        .unwrap();
    all.fill_links(&part, &links).unwrap();
    let (mut each, _) = book();
    for (r, c, a, t) in &notes {
        each.set_comment(&part, *r, *c, t, a).unwrap();
    }
    for (r, c, t, tip) in &links {
        each.set_hyperlink(&part, *r, *c, t, tip.as_deref())
            .unwrap();
    }
    assert_eq!(all.save().unwrap(), each.save().unwrap());
}

#[test]
fn the_last_link_of_a_cell_counts() {
    let link = |u: &str| -> Link { (4, 1, LinkTarget::Url(u.into()), None) };
    let (mut wb, part) = book();
    wb.fill_links(
        &part,
        &[link("https://example.org/a"), link("https://example.org/b")],
    )
    .unwrap();
    let read = wb.read_notes(&part).unwrap().links;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].url.as_deref(), Some("https://example.org/b"));
    let empty = (0, 0, LinkTarget::Location(" ".into()), None);
    assert!(wb.fill_links(&part, &[empty]).is_err());
}
