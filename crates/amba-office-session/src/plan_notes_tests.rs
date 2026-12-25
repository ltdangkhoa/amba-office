//! Notes and links written, read back and undone, and what is refused.

use amba_office::edit::edit_xlsx_bytes;
use rust_xlsxwriter::{Note, Workbook as Writer};

use super::*;
use crate::test_store::{refusal, Desk};

/// `My data`: a note by Lan in B2, plain cells beside it.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("My data").unwrap();
    s.write_string(0, 0, "Item").unwrap();
    s.write_number(1, 1, 5).unwrap();
    let note = Note::new("Check this")
        .set_author("Lan")
        .add_author_prefix(false);
    s.insert_note(1, 1, &note).unwrap();
    wb.save_to_buffer().unwrap()
}

fn ops(at: (u32, u32), edit: &NoteEdit) -> Vec<Op> {
    note_ops("a.xlsx", "My data", at, edit, "Bot 1").unwrap()
}

/// The notes of the sheet once `edits` are written; authors that start with `Bot` are agents.
fn after(edits: &[((u32, u32), NoteEdit)]) -> CellNotes {
    let d = Desk::new("a.xlsx", book());
    let ops: Vec<Op> = edits.iter().flat_map(|(at, e)| ops(*at, e)).collect();
    d.apply_and_undo(&ops);
    let written = edit_xlsx_bytes(&book(), &ops).unwrap().bytes;
    let mut wb = Workbook::open(written).unwrap();
    let part = wb.sheet_part("My data").unwrap();
    sheet_notes(&mut wb, &part, "My data", |a| a.starts_with("Bot")).unwrap()
}

#[test]
fn a_note_is_written_answered_resolved_and_removed() {
    let text = |t: &str| t.to_string();
    let n = after(&[
        ((3, 0), NoteEdit::SetComment { text: text("new") }),
        ((1, 1), NoteEdit::Reply { text: text("done") }),
        ((1, 1), NoteEdit::Resolve { done: true }),
    ]);
    let at = |cell: &str| {
        let place = format!("'My data'!{cell}");
        n.comments.iter().find(|c| c.place == place).unwrap()
    };
    let new = at("A4");
    assert_eq!((new.text.as_str(), new.author.as_str()), ("new", "Bot 1"));
    assert!(new.by_agent && !new.done && new.replies.is_empty());
    let old = at("B2");
    assert!(old.done && !old.by_agent);
    assert_eq!(old.replies.len(), 1);
    assert_eq!(old.replies[0].text, "done");
    assert!(old.replies[0].by_agent);

    assert!(after(&[((1, 1), NoteEdit::DeleteComment)])
        .comments
        .is_empty());
}

fn link(url: &str, location: &str) -> NoteEdit {
    NoteEdit::SetLink {
        url: Some(url.into()),
        location: Some(location.into()),
        tooltip: None,
    }
}

#[test]
fn a_link_is_set_and_removed() {
    let n = after(&[((0, 0), link(" https://example.com ", " "))]);
    assert_eq!(n.links[0].url.as_deref(), Some("https://example.com"));
    assert_eq!(n.links[0].location, None);
    let set = ops((0, 0), &link("", "Sheet2!A1"));
    assert!(matches!(
        &set[..],
        [Op::SetHyperlink { .. }, Op::SetFormat { .. }]
    ));
    assert!(matches!(
        &ops((0, 0), &NoteEdit::RemoveLink)[..],
        [Op::DeleteHyperlink { .. }]
    ));
}

#[test]
fn what_cannot_be_written_is_refused() {
    let refused = |file: &str, at, e: &NoteEdit| refusal(note_ops(file, "S", at, e, "Lan")).0;
    let gone = NoteEdit::DeleteComment;
    assert_eq!(refused("a.xlsx", (MAX_ROWS, 0), &gone), "outside_sheet");
    assert_eq!(refused("a.xlsx", (0, MAX_COLS), &gone), "outside_sheet");
    assert_eq!(refused("a.xlsx", (0, 0), &link(" ", "")), "no_link_target");
    let file = link("file:///etc/hosts", "");
    assert_eq!(refused("a.xlsx", (0, 0), &file), "link_address");
    let resolve = NoteEdit::Resolve { done: true };
    assert_eq!(refused("b/A.XLS", (0, 0), &resolve), "no_resolved_state");
    assert!(note_ops("a.xlsb", "S", (0, 0), &resolve, "Lan").is_ok());
}
