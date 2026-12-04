//! Range and break deletes in paragraphs with tracked changes (WT2): what is removed holds no
//! revision, every revision outside it stays byte for byte and is still accepted or rejected
//! as before; a range or a break inside one is refused.

use super::{delete_break, delete_range};
use crate::docx::para_edit::ParaRefusal;
use crate::docx::para_tracked::tests::{del, gate, ins, r, refused, reviewed, revisions, xml, A};
use crate::docx::review::ReviewAction;
use crate::docx::test_support::mini;

const PPR_CHANGED: &str = r#"<w:pPr><w:jc w:val="center"/><w:pPrChange w:id="5" w:author="Lan" w:date="2026-11-01T09:00:00Z"><w:pPr/></w:pPrChange></w:pPr>"#;

/// "Keep [new ]head tail" (centred, the change recorded) / "middle" / "start [gone ]end".
fn three(middle: &str) -> Vec<u8> {
    mini(&format!(
        "<w:p>{PPR_CHANGED}{}{}{}</w:p>{middle}<w:p>{}{}{}</w:p>",
        r("Keep "),
        ins(1, "new "),
        r("head tail"),
        r("start "),
        del(2, "gone "),
        r("end")
    ))
}

fn plain_middle() -> String {
    format!("<w:p>{}</w:p>", r("middle"))
}

const FIRST: &str = "Keep new head tail";
const LAST: &str = "start end";

#[test]
fn a_range_outside_the_revisions_keeps_them() {
    let input = three(&plain_middle());
    // From "tail" to the deletion's place: the deletion stays with the text after it.
    let done = delete_range(&input, 0, FIRST, 14, 2, LAST, 6).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(done.text, "Keep new head end");
    let out = gate(&input, &done.edited);
    let x = xml(&out);
    assert_eq!(revisions(&x), revisions(&xml(&input)), "revisions kept");
    assert_eq!(x.matches("<w:pPrChange").count(), 1, "{x}");
    assert_eq!(reviewed(&out, ReviewAction::Accept), "Keep new head end");
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Keep head gone end");
    // From the insertion's end: it stays too.
    let done =
        delete_range(&input, 0, FIRST, 9, 1, "middle", 3).unwrap_or_else(|e| panic!("{e:?}"));
    let out = gate(&input, &done.edited);
    assert_eq!(revisions(&xml(&out)), revisions(&xml(&input)));
    assert_eq!(
        reviewed(&out, ReviewAction::Reject),
        "Keep dle\nstart gone end"
    );
}

#[test]
fn a_range_holding_a_revision_is_refused() {
    let input = three(&plain_middle());
    let range = |from_off, to: u32, to_text: &str, to_off| {
        refused(delete_range(
            &input, 0, FIRST, from_off, to, to_text, to_off,
        ))
    };
    // Over the insertion, from inside it, over the deletion.
    assert_eq!(range(2, 1, "middle", 3), ParaRefusal::TrackedInside);
    assert_eq!(range(7, 1, "middle", 3), ParaRefusal::TrackedInside);
    assert_eq!(range(14, 2, LAST, 7), ParaRefusal::TrackedInside);
    // The markup view shows the deleted text: a range ending inside it is refused, one ending
    // before it is mapped onto the final view.
    let markup = "start gone end";
    assert_eq!(range(14, 2, markup, 8), ParaRefusal::TrackedInside);
    let done = delete_range(&input, 0, FIRST, 14, 2, markup, 6).unwrap_or_else(|e| panic!("{e:?}"));
    let out = gate(&input, &done.edited);
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Keep head gone end");
}

#[test]
fn whole_paragraphs_with_revisions_are_refused() {
    let middle = |m: String| {
        let input = three(&m);
        refused(delete_range(&input, 0, FIRST, 14, 2, LAST, 6))
    };
    // Inserted or moved text in a removed paragraph.
    assert_eq!(
        middle(format!("<w:p>{}{}</w:p>", r("a"), ins(3, "b"))),
        ParaRefusal::TrackedInside
    );
    assert_eq!(
        middle(format!(
            r#"<w:p><w:moveTo w:id="3" {A}>{}</w:moveTo></w:p>"#,
            r("moved")
        )),
        ParaRefusal::TrackedInside
    );
    // A tracked paragraph mark, a changed paragraph or a paragraph in an insertion wrapper.
    assert_eq!(
        middle(format!(
            r#"<w:p><w:pPr><w:rPr><w:ins w:id="3" {A}/></w:rPr></w:pPr>{}</w:p>"#,
            r("m")
        )),
        ParaRefusal::Tracked
    );
    assert_eq!(
        middle(format!("<w:p>{PPR_CHANGED}{}</w:p>", r("m"))),
        ParaRefusal::Tracked
    );
    assert_eq!(
        middle(format!(
            r#"<w:ins w:id="3" {A}><w:p>{}</w:p></w:ins>"#,
            r("m")
        )),
        ParaRefusal::Tracked
    );
}

#[test]
fn the_end_paragraphs_marks_are_checked() {
    // The first paragraph's mark goes with the range: a tracked one is refused.
    let marked = mini(&format!(
        r#"<w:p><w:pPr><w:rPr><w:del w:id="3" {A}/></w:rPr></w:pPr>{}</w:p><w:p>{}</w:p>"#,
        r("First"),
        r("Second")
    ));
    assert_eq!(
        refused(delete_range(&marked, 0, "First", 2, 1, "Second", 2)),
        ParaRefusal::Tracked
    );
    // The last paragraph's properties go: a change recorded on them would go too.
    let changed = mini(&format!(
        "<w:p>{}</w:p><w:p>{PPR_CHANGED}{}</w:p>",
        r("First"),
        r("Second")
    ));
    assert_eq!(
        refused(delete_range(&changed, 0, "First", 2, 1, "Second", 2)),
        ParaRefusal::Tracked
    );
}

const BREAK: &str = r#"<w:r><w:br w:type="page"/></w:r>"#;

#[test]
fn a_break_outside_the_revisions_is_removed() {
    let input = mini(&format!(
        "<w:p>{}{BREAK}{}{}</w:p><w:p>{}</w:p>",
        r("Before "),
        ins(1, "new "),
        r("after"),
        r("Next")
    ));
    let done =
        delete_break(&input, 0, "Before new after", 7, false).unwrap_or_else(|e| panic!("{e:?}"));
    let out = gate(&input, &done.edited);
    let x = xml(&out);
    assert!(!x.contains("<w:br"), "{x}");
    assert_eq!(revisions(&x), revisions(&xml(&input)));
    assert_eq!(
        reviewed(&out, ReviewAction::Accept),
        "Before new after\nNext"
    );
    assert_eq!(reviewed(&out, ReviewAction::Reject), "Before after\nNext");
}

#[test]
fn a_break_inside_a_revision_is_refused() {
    let inserted = mini(&format!(
        r#"<w:p>{}<w:ins w:id="1" {A}>{BREAK}</w:ins>{}</w:p>"#,
        r("Before"),
        r("after")
    ));
    assert_eq!(
        refused(delete_break(&inserted, 0, "Beforeafter", 6, false)),
        ParaRefusal::TrackedInside
    );
    let deleted = mini(&format!(
        r#"<w:p>{}<w:del w:id="1" {A}>{BREAK}</w:del>{}</w:p>"#,
        r("Before"),
        r("after")
    ));
    assert_eq!(
        refused(delete_break(&deleted, 0, "Beforeafter", 6, false)),
        ParaRefusal::TrackedInside
    );
    // Removing a break paragraph whose properties record a change would drop the change.
    let changed = mini(&format!(
        "<w:p>{PPR_CHANGED}{BREAK}</w:p><w:p>{}</w:p>",
        r("Next")
    ));
    assert_eq!(
        refused(delete_break(&changed, 0, "", 0, true)),
        ParaRefusal::Tracked
    );
    // Without dropping the paragraph, the break goes and the change stays.
    let done = delete_break(&changed, 0, "", 0, false).unwrap_or_else(|e| panic!("{e:?}"));
    let out = gate(&changed, &done.edited);
    assert_eq!(xml(&out).matches("<w:pPrChange").count(), 1);
}
