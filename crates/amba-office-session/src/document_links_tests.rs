//! The links of a page as a viewer gets them, the questions beside them, and which edits are
//! refused because their place comes from an older layout.

use amba_office::docx::para_edit::{edit_paragraph_text, ParaError};
use amba_office::docx::test_support::mini;

use super::*;
use crate::kept_lines::KEPT_TEXTS;
use crate::page_layout::PageLayout;
use crate::test_store::{host_session, refusal, Desk};
use crate::{Actor, DocumentOptions, LayoutAsk, Limits, PageUpdate, Precondition, WriteMeta};

const PARAGRAPHS: u32 = 300;

fn line(i: u32) -> String {
    format!("Mục {i}: doanh thu thuần tăng so với năm trước, chi phí bán hàng giảm nhẹ và lợi nhuận gộp cải thiện trong kỳ báo cáo số {i}.")
}

fn docx(texts: &[String]) -> Vec<u8> {
    let paragraph =
        |t: &String| format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>");
    mini(&texts.iter().map(paragraph).collect::<String>())
}

fn long() -> Vec<String> {
    (0..PARAGRAPHS).map(line).collect()
}

fn open(d: &Desk) -> PageLayout {
    d.session.documents().verify_layouts(true);
    let ask = LayoutAsk::new(false).with_updates().with_lines();
    d.session.document_layout(&d.target, &ask).unwrap()
}

/// Types over the paragraph on `base`, and answers the file's new version.
fn write(
    d: &Desk,
    base: impl Into<Version>,
    change: (u32, &str, &str),
) -> Result<Version, SessionError> {
    write_in(&d.session, d, base, change)
}

fn write_in(
    session: &Session,
    d: &Desk,
    base: impl Into<Version>,
    (paragraph, old, new): (u32, &str, &str),
) -> Result<Version, SessionError> {
    let base = Precondition::Version(base.into());
    let options = DocumentOptions::default().with_burst("typing-1");
    let meta = WriteMeta::new(&Actor::Owner, "page");
    let edit = |package: &[u8]| match edit_paragraph_text(package, paragraph, old, new) {
        Ok(done) => Ok(done.edited),
        Err(ParaError::Refused(r)) => Err(SessionError::invalid(r.code(), r.message())),
        Err(ParaError::Failed(m)) => Err(SessionError::invalid("edit", m)),
    };
    let out = session.edit_document(&d.target, &base, options, &meta, edit)?;
    Ok(out.write.version.unwrap())
}

fn links(d: &Desk, held: &PageLayout, page: u32) -> (PageLinks, u32) {
    let page = (d.session).document_page_with_links(&d.target, page, &ShownLayout::from(held));
    let bytes = page.unwrap().into_bytes();
    let (links, head) = PageLinks::from_bytes(&bytes).unwrap();
    assert_eq!(&bytes[head.len..head.len + 4], b"AMBP");
    (links, head.generation)
}

fn update(d: &Desk, held: &PageLayout) -> (PageLayout, Vec<u32>, Vec<u32>) {
    let update = (d.session).document_update(&d.target, &ShownLayout::from(held));
    let update = update.unwrap();
    let PageUpdate::Delta {
        changed, relinked, ..
    } = &update
    else {
        panic!("a difference from the layout held")
    };
    (update.apply(held), changed.clone(), relinked.clone())
}

fn is_conflict<T: std::fmt::Debug>(r: Result<T, SessionError>, now: &Version) {
    match r {
        Err(SessionError::Conflict { current, .. }) => assert_eq!(current.as_ref(), Some(now)),
        r => panic!("not refused: {r:?}"),
    }
}

#[test]
fn an_edit_with_a_place_needs_the_layout_it_comes_from() {
    let d = Desk::new("a.docx", docx(&long()));
    let first = open(&d);
    let (a, b) = (line(5), format!("{}!", line(5)));
    let v1 = write(&d, first.seen.as_str(), (5, &a, &b)).unwrap();
    assert_eq!(v1, d.version(), "the answer names no layout");
    let bytes = d.bytes();

    // The layout before the edit: its version is over.
    is_conflict(write(&d, first.seen.as_str(), (5, &b, &a)), &v1);
    let newer = update(&d, &first).0;
    assert_ne!(newer.generation, first.generation);
    // The right file with another layout, an unknown one, and one that cannot be read.
    let other = [
        v1.seen_in(first.generation),
        v1.seen_in(u32::MAX),
        Version::from(format!("{v1}@")),
    ];
    for base in other {
        is_conflict(write(&d, base.clone(), (5, &b, &a)), &v1);
        let check = d.session.check_paragraph(&d.target, 5, &b, &base);
        assert!(check.is_err(), "{base}");
    }
    for base in [&newer.seen, &newer.file_version] {
        let base = Version::from(base.as_str());
        (d.session.check_paragraph(&d.target, 5, &b, &base)).unwrap();
    }
    assert!(d.bytes() == bytes, "nothing was written");
    write(&d, newer.seen.as_str(), (5, &b, &a)).unwrap();
}

/// A part of an app shows the file in one session, another one writes it in its own.
#[test]
fn a_page_of_one_session_is_edited_through_another() {
    let d = Desk::new("a.docx", docx(&long()));
    let first = open(&d);
    let (writer, _host) = host_session(Limits::default());
    let (a, b) = (line(5), format!("{}!", line(5)));
    let v1 = write_in(&writer, &d, first.seen.as_str(), (5, &a, &b)).unwrap();
    d.session.documents().invalidate(&d.path);
    let newer = update(&d, &first).0;
    let old = v1.seen_in(first.generation);
    is_conflict(write_in(&writer, &d, old, (5, &b, &a)), &v1);
    write_in(&writer, &d, newer.seen.as_str(), (5, &b, &a)).unwrap();
}

/// The changes shown and hidden: an edit goes from either, and an update of one view leaves the
/// other one's places good.
#[test]
fn two_views_of_a_file_do_not_refuse_each_other() {
    let d = Desk::new("a.docx", docx(&long()));
    let hidden = open(&d);
    let ask = LayoutAsk::new(true).with_updates().with_lines();
    let shown = d.session.document_layout(&d.target, &ask).unwrap();
    assert_ne!(shown.generation, hidden.generation);
    let (a, b) = (line(5), format!("{}!", line(5)));
    write(&d, hidden.seen.as_str(), (5, &a, &b)).unwrap();
    let hidden = update(&d, &hidden).0;
    let shown = update(&d, &shown).0;
    assert_ne!(shown.generation, hidden.generation);
    let v = write(&d, shown.seen.as_str(), (5, &b, &a)).unwrap();
    is_conflict(write(&d, hidden.seen.as_str(), (5, &a, &b)), &v);
    // Only one view is brought up to date: its places are good, the other one's are not.
    let newer = update(&d, &hidden).0;
    is_conflict(write(&d, shown.seen.as_str(), (5, &a, &b)), &v);
    write(&d, newer.seen.as_str(), (5, &a, &b)).unwrap();
}

#[test]
fn a_file_that_was_closed_leaves_nothing_behind() {
    let kept = |path: &Path| current().0.iter().filter(|s| s.path == path).count();
    let d = Desk::new("a.docx", docx(&long()));
    let marked = LayoutAsk::new(true).with_lines();
    for _ in 0..3 {
        let l = open(&d);
        d.session.document_layout(&d.target, &marked).unwrap();
        assert_eq!(kept(&d.path), 2, "one for each view");
        d.session.close(&d.target);
        assert_eq!(kept(&d.path), 0);
        assert!(!is_current(&d.path, l.generation));
    }
    // The file is gone before it is closed, and a session ends with a file open.
    open(&d);
    std::fs::remove_file(&d.path).unwrap();
    d.session.close(&d.target);
    assert_eq!(kept(&d.path), 0);
    let d = Desk::new("b.docx", docx(&long()));
    open(&d);
    let path = d.path.clone();
    drop(d);
    assert_eq!(kept(&path), 0);
}

/// The list has a bound. A layout that fell out of it is not current any more; the one shown right
/// now never falls out.
#[test]
fn a_layout_that_fell_out_of_the_list_is_not_current() {
    let mut list = ShownList(Vec::new());
    let file = |i: u32| PathBuf::from(format!("{i}.docx"));
    let shown = |i: u32, generation| Shown {
        by: 1,
        path: file(i),
        file: file(i),
        markup: false,
        generation,
    };
    let last = KEPT_NUMBERS as u32 + 9;
    for i in 0..=last {
        list.add(shown(i, 100 + i));
        assert!(list.has(&file(i), 100 + i), "shown right now");
        // The viewer of the first file goes on asking.
        list.add(shown(0, 10_000 + i));
        assert!(list.has(&file(0), 10_000 + i) && !list.has(&file(0), 9_999 + i));
        assert!(list.0.len() <= KEPT_NUMBERS);
    }
    assert!(!list.has(&file(1), 101), "it fell out");
    assert!(list.has(&file(last), 100 + last) && list.has(&file(0), 10_000 + last));
}

/// Typing goes on in the session's own text: the second burst is written on the version of the
/// first, without waiting for a layout.
#[test]
fn a_burst_follows_another_before_the_new_pages_are_there() {
    let d = Desk::new("a.docx", docx(&long()));
    let held = open(&d);
    let texts = [line(7), format!("{}a", line(7)), format!("{}ab", line(7))];
    let v1 = write(&d, d.version(), (7, &texts[0], &texts[1])).unwrap();
    let v2 = write(&d, v1.clone(), (7, &texts[1], &texts[2])).unwrap();
    assert_eq!(v2, d.version());
    let fresh = update(&d, &held).0;
    let own = fresh.fragments.iter().filter(|f| f.paragraph == 7);
    assert_eq!(own.map(|f| f.text.as_str()).collect::<String>(), texts[2]);
    // It is still checked by the version.
    is_conflict(write(&d, v1, (7, &texts[2], &texts[0])), &v2);
}

#[test]
fn a_layout_made_again_keeps_its_number() {
    let d = Desk::new("a.docx", docx(&long()));
    let held = open(&d);
    assert!(held.generation > 0);
    d.session.documents().invalidate(&d.path);
    assert_eq!(open(&d).generation, held.generation);
    let marked = LayoutAsk::new(true).with_lines();
    let marked = d.session.document_layout(&d.target, &marked).unwrap();
    assert_ne!(marked.generation, held.generation, "another view");
    // Both views are open: places of either are good.
    let docs = d.session.documents();
    assert!(is_current(&d.path, held.generation));
    assert!(is_current(&d.path, marked.generation));
    docs.release(&d.path);
    assert!(!is_current(&d.path, held.generation));
}

/// The first pages are a layout of their own; its pages are answered while they are held.
#[test]
fn the_first_pages_have_their_own_number() {
    let d = Desk::new("a.docx", docx(&long()));
    let ask = LayoutAsk::new(false).first(3).with_lines();
    let first = d.session.document_layout(&d.target, &ask).unwrap();
    assert!(first.partial.is_some());
    assert_eq!(links(&d, &first, 2).1, first.generation);
    // The whole one is there, but no viewer has it yet.
    let whole = d.session.documents().get(&d.path, &d.version(), false);
    assert_ne!(whole.unwrap().generation, first.generation);
    assert_eq!(links(&d, &first, 0).1, first.generation);
    assert!(is_current(&d.path, first.generation));
    // What a viewer sends back says by itself which of the two it holds.
    let seen = ShownLayout::new(first.seen.as_str(), false);
    let page = (d.session).document_page_with_links(&d.target, 0, &seen);
    let bytes = page.unwrap().into_bytes();
    let (_, head) = PageLinks::from_bytes(&bytes).unwrap();
    assert_eq!(head.generation, first.generation);
    let hit = |held: &ShownLayout| {
        (d.session).document_hit(&d.target, held, (0, 100.0, 100.0), Area::Text)
    };
    assert_eq!(hit(&seen).unwrap().unwrap().generation, first.generation);
    let (newer, _, relinked) = update(&d, &first);
    assert!(!is_current(&d.path, first.generation));
    assert_eq!(relinked, [2], "the last of them goes on on a page now");
    is_conflict(hit(&seen), &d.version());
    let now = hit(&ShownLayout::new(newer.seen.as_str(), false));
    assert_eq!(now.unwrap().unwrap().generation, newer.generation);
    assert_eq!(links(&d, &newer, 2).1, newer.generation);
}

/// A viewer compares the base of an update with what it holds, so it is the string it sent. The
/// first pages and the whole document have one file version.
#[test]
fn an_update_names_its_base_as_it_was_asked() {
    let d = Desk::new("a.docx", docx(&long()));
    let ask = LayoutAsk::new(false).first(3).with_lines();
    let first = d.session.document_layout(&d.target, &ask).unwrap();
    assert!(first.partial.is_some());
    let base = |held: ShownLayout, from: &PageLayout| {
        let update = d.session.document_update(&d.target, &held).unwrap();
        let PageUpdate::Delta { base_version, .. } = &update else {
            panic!("a difference from the layout held")
        };
        (base_version.clone(), update.apply(from))
    };
    let shown = |name: &str| ShownLayout::new(name, false);
    // `seen` says without another word that it is the first pages.
    let (plain, seen) = (first.file_version.as_str(), first.seen.as_str());
    let (name, whole) = base(shown(seen), &first);
    assert_eq!(name, seen);
    assert_eq!(
        base(shown(plain).partial(true), &first),
        (plain.to_string(), whole.clone())
    );
    assert!(whole.partial.is_none() && whole.page_count > first.page_count);
    assert_eq!(whole.file_version, plain);
    assert_ne!(whole.seen, seen);

    // The whole one, unchanged and after an edit.
    for edit in [false, true] {
        if edit {
            write(&d, plain, (5, &line(5), "x")).unwrap();
        }
        let (name, new) = base(shown(&whole.seen), &whole);
        assert_eq!(name, whole.seen);
        assert_eq!(base(shown(plain), &whole), (plain.to_string(), new.clone()));
        assert_eq!(new.seen == whole.seen, !edit);
    }
    // A layout nobody was answered with is no base.
    let other = d.version().seen_in(u32::MAX).to_string();
    let update = d.session.document_update(&d.target, &shown(&other));
    assert!(matches!(update.unwrap(), PageUpdate::Full { .. }));
}

/// A viewer that keeps the pages an update does not name has the links of the new layout.
#[test]
fn an_update_names_the_pages_with_other_links() {
    let mut texts = long();
    let d = Desk::new("a.docx", docx(&texts));
    let mut held = open(&d);
    let mut pages: Vec<PageLinks> = Vec::new();
    for p in 0..held.page_count {
        pages.push(links(&d, &held, p).0);
    }
    let mut said = Vec::new();
    // A letter; a paragraph more in the middle and at the start; one less; more pages at the end;
    // many less.
    for step in 0..6 {
        match step {
            0 => {
                let last = texts[150].pop().unwrap();
                texts[150] += if last == '.' { "!" } else { "." };
            }
            1 => texts.insert(151, String::new()),
            2 => texts.insert(1, "Mới".into()),
            3 => drop(texts.remove(1)),
            4 => texts.extend((0..60).map(line)),
            _ => texts.truncate(200),
        }
        std::fs::write(&d.path, docx(&texts)).unwrap();
        let (newer, changed, relinked) = update(&d, &held);
        said.push((changed.len(), relinked.len()));
        held = newer;
        let mut own = Vec::new();
        for p in 0..held.page_count {
            let named = changed.contains(&p) || relinked.contains(&p);
            own.push(match pages.get(p as usize).filter(|_| !named) {
                Some(kept) => kept.clone(),
                None => links(&d, &held, p).0,
            });
        }
        pages = own;
        let fresh = Desk::new("b.docx", docx(&texts));
        let whole = open(&fresh);
        for (p, own) in pages.iter().enumerate() {
            let must = links(&fresh, &whole, p as u32).0;
            assert!(*own == must, "step {step}, page {p} of {}", held.page_count);
        }
    }
    println!("changed and relinked: {said:?}");
    assert_eq!(said[0], (1, 0), "a letter leaves the links of the others");
}

fn at(paragraph: u32, offset: u32, page: u32) -> StepFrom {
    StepFrom {
        paragraph,
        offset,
        side: Side::After,
        page,
    }
}

#[test]
fn questions_are_answered_over_all_pages() {
    let d = Desk::new("a.docx", docx(&long()));
    let l = open(&d);
    let held = ShownLayout::from(&l);
    let ask = |from, by, dir| {
        let ask = DocumentStep {
            from,
            by,
            dir,
            area: Area::Text,
        };
        d.session.document_step(&d.target, &held, &ask).unwrap()
    };
    let end = ask(at(0, 0, 0), StepBy::DocumentEdge, Dir::Forward).unwrap();
    let last = line(PARAGRAPHS - 1).chars().count() as u32;
    assert_eq!((end.to.page, end.to.paragraph), (l.page_count - 1, 299));
    assert_eq!((end.to.offset, end.generation), (last, l.generation));
    // From the last line of a page to the next one.
    let first = l.fragments.iter().find(|f| f.page == 1).unwrap();
    let by = StepBy::Line { goal_x: 0.0 };
    let from = at(first.paragraph, first.start, 1);
    let up = ask(from, by, Dir::Back).unwrap().to;
    assert_eq!(up.page, 0);
    let side = if up.side == "before" {
        Side::Before
    } else {
        Side::After
    };
    let from = StepFrom {
        side,
        ..at(up.paragraph, up.offset, 0)
    };
    let down = ask(from, by, Dir::Forward).unwrap().to;
    assert_eq!((down.page, down.paragraph), (1, first.paragraph));
    let word = ask(at(3, 1, 0), StepBy::WordAt, Dir::Forward).unwrap();
    assert_eq!((word.from.offset, word.to.offset, word.exact), (0, 4, true));
    assert_eq!(ask(at(9_999, 0, 0), StepBy::Char, Dir::Forward), None);

    let json = serde_json::to_value(word).unwrap();
    assert_eq!(json["to"]["side"], "after");
    assert_eq!(json["to"]["index"], 4);

    let point = (1, 100.0, 100.0);
    let hit = d.session.document_hit(&d.target, &held, point, Area::Text);
    assert_eq!(hit.unwrap().unwrap().from.page, 1);
    let old = held.clone().with_generation(l.generation + 1);
    let hit = d.session.document_hit(&d.target, &old, point, Area::Text);
    is_conflict(hit, &d.version());
}

/// The place of an offset on a page the viewer has not loaded, and inside text without places.
#[test]
fn a_place_is_answered_wherever_it_is() {
    let run = |t: &str| format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>");
    // A letter and its point in two looks: the text drawn as one starts inside a letter.
    let last = [
        run("Tên ש"),
        run("\u{5B8}לום עולם sau").replace("<w:t", "<w:rPr><w:b/></w:rPr><w:t"),
    ]
    .concat();
    let body: String = (0..200)
        .map(|i| format!("<w:p>{}</w:p>", run(&line(i))))
        .collect();
    let d = Desk::new("a.docx", mini(&format!("{body}<w:p>{last}</w:p>")));
    let l = open(&d);
    let held = ShownLayout::from(&l);
    let place = |from| {
        let ask = DocumentStep {
            from,
            by: StepBy::Place,
            dir: Dir::Forward,
            area: Area::Text,
        };
        d.session.document_step(&d.target, &held, &ask).unwrap()
    };
    for paragraph in [0, 77, 140, 199] {
        for offset in [0, 9, 60, 110] {
            let to = place(at(paragraph, offset, 0)).unwrap();
            assert_eq!((to.to.paragraph, to.to.offset), (paragraph, offset));
            assert_eq!((to.from, to.exact), (to.to, true));
            // The page it names makes no difference.
            assert_eq!(place(at(paragraph, offset, l.page_count - 1)), Some(to));
        }
    }
    assert_eq!(place(at(9_999, 0, 0)), None);
    let links = links(&d, &l, l.page_count - 1).0;
    let own = links.pieces.last().unwrap().lines.last().unwrap();
    let [unknown] = own.unknown[..] else {
        panic!("one unknown text: {own:?}")
    };
    assert_eq!(unknown, 4);
    let end = 4 + "ש\u{5B8}לום עולם".chars().count() as u32;
    for (offset, nearer) in [(4, 4), (6, 4), (end - 1, end), (end, end)] {
        let to = place(at(200, offset, 0)).unwrap();
        assert_eq!(to.to.offset, nearer);
        assert_eq!(to.exact, offset == nearer);
    }
}

/// Inside text drawn from right to left a question has the places the links have.
#[test]
fn text_from_right_to_left_is_answered_by_the_same_places() {
    let text = "Tên שלום עולם sau";
    let d = Desk::new("a.docx", docx(&[text.to_string()]));
    let l = open(&d);
    let held = ShownLayout::from(&l);
    let step = |offset, by, dir| {
        let ask = DocumentStep {
            from: at(0, offset, 0),
            by,
            dir,
            area: Area::Text,
        };
        let to = d.session.document_step(&d.target, &held, &ask);
        to.unwrap().unwrap()
    };
    let y = l.fragments[0].rect.y + 5.0;
    let n = text.chars().count() as u32;
    for offset in 0..n {
        let next = step(offset, StepBy::Char, Dir::Forward);
        assert_eq!((next.to.offset, next.to.index), (offset + 1, offset + 1));
        // The word has the offsets 4 to 13.
        assert_eq!(next.exact, !(5..13).contains(&next.to.offset), "{offset}");
        let point = (0, next.to.x, y);
        let hit = d.session.document_hit(&d.target, &held, point, Area::Text);
        assert_eq!(hit.unwrap().unwrap().to, next.to);
    }
    let word = step(10, StepBy::WordAt, Dir::Forward);
    assert_eq!(
        (word.from.offset, word.to.offset),
        (9, 14),
        "with the space"
    );
    let links = links(&d, &l, 0).0;
    assert_eq!(links.pieces[0].lines[0].turned.len(), 1);
    assert!(links.pieces[0].lines[0].unknown.is_empty());
    refusal(write(&d, l.seen.as_str(), (0, "x", "y")));
}

/// The first pages are up and the whole document is asked for. A page of the first ones is asked for
/// at the same time and answered after the update was made: the update cannot name it, as nobody had
/// its links, and the viewer still holds the first pages when it comes. So it must not come.
#[test]
fn a_page_with_older_links_does_not_come_after_the_update() {
    let d = Desk::new("a.docx", docx(&long()));
    let ask = LayoutAsk::new(false).first(3).with_lines();
    let first = d.session.document_layout(&d.target, &ask).unwrap();
    assert!(first.partial.is_some());
    let (newer, changed, relinked) = update(&d, &first);
    let must = links(&d, &newer, 2).0;
    let held = ShownLayout::from(&first);
    match (d.session).document_page_with_links(&d.target, 2, &held) {
        Err(SessionError::Conflict { .. }) => {}
        Err(e) => panic!("{e:?}"),
        Ok(late) => {
            let (late, _) = PageLinks::from_bytes(&late.into_bytes()).unwrap();
            let named = changed.contains(&2) || relinked.contains(&2);
            assert!(named || late == must, "the viewer keeps the older links");
        }
    }
}

/// An update compares with the links a viewer was answered with, so they are still known when the
/// same layout was made and answered again.
#[test]
fn a_layout_made_again_knows_the_links_that_were_sent() {
    let d = Desk::new("a.docx", docx(&long()));
    let held = open(&d);
    links(&d, &held, 0);
    let known = || {
        let shown = ShownLayout::from(&held);
        let laid = d.session.documents().shown_as(&d.path, &shown).unwrap();
        laid.links.0[0].get().is_some()
    };
    assert!(known());
    d.session.documents().invalidate(&d.path);
    assert_eq!(open(&d).generation, held.generation);
    assert!(known());
}

/// The links of a page are written from three pages. While pages are asked for one after the other,
/// and in the update after an edit, the text of each page is made once.
#[test]
fn the_text_of_a_page_is_made_once_for_all_links() {
    let mut texts = long();
    let d = Desk::new("a.docx", docx(&texts));
    // Without the check of each update, which writes all links again.
    let ask = LayoutAsk::new(false).with_updates().with_lines();
    let held = d.session.document_layout(&d.target, &ask).unwrap();
    let laid = || (d.session.documents().get(&d.path, &d.version(), false)).unwrap();
    let once = |mut made: Vec<usize>| {
        let all = made.len();
        made.sort_unstable();
        made.dedup();
        assert_eq!(made.len(), all, "a page was made again: {made:?}");
        made
    };
    assert!(held.page_count > 6, "{} pages", held.page_count);
    for p in 0..held.page_count {
        links(&d, &held, p);
    }
    let all: Vec<usize> = (0..held.page_count as usize).collect();
    assert_eq!(once(laid().lines.made()), all);
    links(&d, &held, 0);
    assert!(laid().lines.made().is_empty(), "links are written once");

    let old = laid();
    let last = texts[150].pop().unwrap();
    texts[150] += if last == '.' { "!" } else { "." };
    std::fs::write(&d.path, docx(&texts)).unwrap();
    let (newer, changed, _) = update(&d, &held);
    assert_eq!(changed.len(), 1, "{changed:?}");
    let around = once(laid().lines.made());
    let page = changed[0] as usize;
    let near = page.saturating_sub(3)..=page + 3;
    assert!(around.iter().all(|p| near.contains(p)), "{around:?}");
    // The changed page comes with links of its own, from pages the update has read.
    links(&d, &newer, changed[0]);
    assert!(laid().lines.made().is_empty(), "read by the update");

    assert_eq!(old.lines.texts(), 0, "an older version keeps no text");
    assert!(laid().lines.texts() <= KEPT_TEXTS);
}
