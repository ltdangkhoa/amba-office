//! Damaged `.ppt` files (BIN35): the lenient read repairs what Apache POI repairs, and a save
//! from a repaired read writes a clean file that passes the binary gate.

use serde_json::json;

use super::persist::{record_at, Persist};
use super::test_writer::sample;
use super::tests_save::{run, slides, texts};
use crate::odraw::{u32_at, Limits};

/// Rewrites the `PowerPoint Document` stream of `ppt` with `f`.
fn with_stream(ppt: &[u8], f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let file = crate::cfb::Compound::open(ppt, &crate::cfb::Limits::default()).unwrap();
    let mut stream = file.stream("PowerPoint Document").unwrap();
    f(&mut stream);
    crate::cfb::Writer::new()
        .stream("Current User", file.stream("Current User").unwrap())
        .stream("PowerPoint Document", stream)
        .stream("Pictures", file.stream("Pictures").unwrap())
        .finish()
        .unwrap()
}

/// Rewrites the `Current User` stream of `ppt` with `user`.
fn with_user(ppt: &[u8], user: Vec<u8>) -> Vec<u8> {
    let file = crate::cfb::Compound::open(ppt, &crate::cfb::Limits::default()).unwrap();
    let mut w = crate::cfb::Writer::copy_of(&file).unwrap();
    w.replace("Current User", user);
    w.finish().unwrap()
}

fn over_long() -> Vec<u8> {
    super::test_writer::sample_damaged()
}

#[test]
fn a_record_past_its_container_is_clamped_and_reported() {
    let input = over_long();
    let file = crate::cfb::Compound::open(&input, &crate::cfb::Limits::default()).unwrap();
    let s = file.stream("PowerPoint Document").unwrap();
    let p = Persist::read(&s, &[]).unwrap();
    let strict = |&&at: &&usize| record_at(&s[at..], at, &Limits::default()).is_err();
    assert_eq!(
        p.offsets.values().filter(strict).count(),
        1,
        "one object is damaged"
    );
    let c = super::convert(&input).unwrap();
    assert_eq!(c.report.repairs, ["record length past its container"]);
    assert_eq!(super::repairs(&input), c.report.repairs);
    assert!(super::repairs(&sample(false)).is_empty(), "a sound file");
    assert_eq!(slides(&input), slides(&sample(false)), "nothing lost");
}

#[test]
fn a_save_from_a_repaired_read_writes_a_clean_file() {
    let input = over_long();
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Đã sửa" }]),
    )
    .unwrap();
    assert!(super::repairs(&e.bytes).is_empty(), "the output is clean");
    assert_eq!(texts(&slides(&e.bytes)[0])[0], "Đã sửa");
    let base = super::convert(&input).unwrap();
    let r = crate::gate_bin::verify_ppt_save(&input, &base, &e.twin, &e.bytes, &e.scope);
    assert!(r.ok && r.repaired, "{r:?}");
}

#[test]
fn the_binary_gate_rejects_a_save_that_keeps_the_damage() {
    let input = over_long();
    let base = super::convert(&input).unwrap();
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 2, "shape_id": 2, "text": "x" }]),
    )
    .unwrap();
    // Put the over-long length back into the saved slide 1.
    let persist = base.index.slides[0].persist;
    let tampered = with_stream(&e.bytes, |s| {
        let file = crate::cfb::Compound::open(&e.bytes, &crate::cfb::Limits::default()).unwrap();
        let user = file.stream("Current User").unwrap();
        let p = Persist::read(s, &user).unwrap();
        let last = p
            .object(persist, &Limits::default())
            .unwrap()
            .children
            .last()
            .unwrap()
            .offset;
        let len = u32::from_le_bytes(s[last + 4..last + 8].try_into().unwrap());
        s[last + 4..last + 8].copy_from_slice(&(len + 64).to_le_bytes());
    });
    let r = crate::gate_bin::verify_ppt_save(&input, &base, &e.twin, &tampered, &e.scope);
    assert!(!r.ok, "{r:?}");
    assert!(r.problems.iter().any(|p| p.contains("damaged")), "{r:?}");
}

#[test]
fn a_lost_edit_chain_is_read_from_the_persist_directory() {
    let input = with_stream(&sample(false), |s| {
        // Overwrite the UserEditAtom's type: no edit is left to start from.
        let at = (0..s.len() - 4)
            .rev()
            .find(|&i| s[i + 2..i + 4] == 0x0FF5u16.to_le_bytes() && s[i..i + 2] == [0, 0])
            .unwrap();
        s[at + 2..at + 4].copy_from_slice(&0x0FFFu16.to_le_bytes());
    });
    let c = super::convert(&input).unwrap();
    assert_eq!(c.report.repairs, ["user edits lost"]);
    assert_eq!(slides(&input), slides(&sample(false)));
    let e = run(
        &input,
        json!([{ "op": "set_notes", "slide": 1, "text": "Ghi chú" }]),
    )
    .unwrap();
    assert!(
        super::repairs(&e.bytes).is_empty(),
        "the save writes a new user edit"
    );
}

#[test]
fn a_damaged_current_user_is_written_anew() {
    let input = with_user(&sample(true), vec![0xF6, 0x0F, 0, 0]);
    let e = run(
        &input,
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Mới" }]),
    )
    .unwrap();
    let file = crate::cfb::Compound::open(&e.bytes, &crate::cfb::Limits::default()).unwrap();
    let user = file.stream("Current User").unwrap();
    let s = file.stream("PowerPoint Document").unwrap();
    assert_eq!(
        Persist::read(&s, &user).unwrap().edit,
        Some(u32_at(&user, 16) as usize)
    );
    assert_eq!(texts(&slides(&e.bytes)[0])[0], "Mới");
}
