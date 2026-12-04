//! Incremental layout (a [`LayoutCache`] shared by the versions of a document) gives the same
//! pages as a full layout, after every step of random owner edits: typing, deleting, Enter,
//! Bold, a list toggle, a table row and a page break, on the perf document (with a `PAGE` /
//! `NUMPAGES` footer and a table of contents) and on the sample documents (balanced columns,
//! footnotes and endnotes, floating objects that wrap text, multi-level numbering).

use super::super::{LayoutCache, LayoutOptions, PagedDocument};
use super::{fonts, perf_doc, samples, thuyet_minh};
use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::owner_list::{list_edit, ListAction};
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::para_split::split_paragraph;
use crate::docx::table_edit::{edit_table, insert_page_break_at, RowSide, TableEdit};
use crate::docx::toc::{layout_fresh, TocView};

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn fld(kind: &str) -> String {
    format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#)
}

/// The perf document, `sections` long, with a stale table of contents first (one entry per
/// heading) and a footer
/// "Trang PAGE / NUMPAGES".
pub fn perf_with_fields(sections: usize) -> Vec<u8> {
    let entry = |t: &str| {
        format!(
            r#"<w:p><w:r><w:t xml:space="preserve">{t}</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>9</w:t></w:r></w:p>"#
        )
    };
    let toc = format!(
        r#"<w:p>{}<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r>{}<w:r><w:t>Mục 1</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>9</w:t></w:r></w:p>{}<w:p>{}</w:p>"#,
        fld("begin"),
        fld("separate"),
        (2..=sections)
            .map(|s| entry(&format!("Mục {s}")))
            .collect::<String>(),
        fld("end"),
    );
    let footer = format!(
        r#"<w:r><w:t xml:space="preserve">Trang </w:t></w:r>{}<w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r>{}<w:r><w:t>1</w:t></w:r>{}<w:r><w:t xml:space="preserve"> / </w:t></w:r>{}<w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r>{}<w:r><w:t>1</w:t></w:r>{}"#,
        fld("begin"),
        fld("separate"),
        fld("end"),
        fld("begin"),
        fld("separate"),
        fld("end"),
    );
    perf_doc::package(format!("{toc}{}", perf_doc::body(sections)), &footer)
}

fn lay(bytes: &[u8], markup: bool) -> (PagedDocument, TocView) {
    let o = LayoutOptions {
        markup,
        ..LayoutOptions::default()
    };
    layout_fresh(bytes, fonts(), &o).expect("layout")
}

/// One random owner edit of `bytes` (laid out as `doc`); `None` when it was refused.
fn edit(bytes: &[u8], doc: &PagedDocument, rng: &mut Rng) -> Option<(Vec<u8>, &'static str)> {
    let paras: Vec<usize> = (0..doc.texts.len())
        .filter(|&i| doc.texts[i].chars().count() > 4)
        .collect();
    let idx = *paras.get(rng.below(paras.len()))?;
    let text = doc.texts[idx].clone();
    let chars: Vec<char> = text.chars().collect();
    let spaces: Vec<usize> = chars
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == ' ')
        .map(|(i, _)| i)
        .collect();
    let at = spaces
        .get(rng.below(spaces.len()))
        .copied()
        .unwrap_or(chars.len());
    let span = |a: usize, b: usize| Span {
        from: idx as u32,
        from_text: text.clone(),
        from_offset: a,
        to: idx as u32,
        to_text: text.clone(),
        to_offset: b,
    };
    let op = rng.below(7);
    let out = match op {
        0 => {
            let mut s: String = chars[..at].iter().collect();
            s.push_str(" thêm chữ gõ vào");
            s.extend(&chars[at..]);
            edit_paragraph_text(bytes, idx as u32, &text, &s).map(|e| (e.edited.bytes, "type"))
        }
        1 => {
            let end = (at + 1 + rng.below(12)).min(chars.len());
            let mut s: String = chars[..at].iter().collect();
            s.extend(&chars[end..]);
            edit_paragraph_text(bytes, idx as u32, &text, &s).map(|e| (e.edited.bytes, "delete"))
        }
        2 => split_paragraph(bytes, idx as u32, &text, at).map(|e| (e.edited.bytes, "enter")),
        3 => {
            let change = FormatChange {
                bold: Some(true),
                ..FormatChange::default()
            };
            format_span(bytes, &span(0, at.max(1)), &change).map(|e| (e.edited.bytes, "bold"))
        }
        4 => {
            let action = if rng.below(2) == 0 {
                ListAction::Number
            } else {
                ListAction::Bullet
            };
            list_edit(bytes, &span(0, 0), action).map(|e| (e.edited.bytes, "list"))
        }
        5 => {
            if doc.tables.is_empty() {
                return None;
            }
            let table = rng.below(doc.tables.len());
            let e = TableEdit::InsertRows {
                table,
                at: 0,
                count: 1,
                side: RowSide::Below,
            };
            edit_table(bytes, &e).map(|e| (e.edited.bytes, "row"))
        }
        _ => insert_page_break_at(bytes, idx as u32, &text, at)
            .map(|e| (e.edited.bytes, "page break")),
    };
    out.ok()
}

/// Runs `steps` random edits on `bytes`, comparing the cached layout with a full one each time;
/// returns how many edits went through, by kind.
fn check(
    name: &str,
    mut bytes: Vec<u8>,
    steps: usize,
    seed: u64,
    markup: bool,
) -> Vec<&'static str> {
    let cache = LayoutCache::new();
    let mut rng = Rng(seed);
    let first = cache.run(|| lay(&bytes, markup));
    assert_eq!(first, lay(&bytes, markup), "{name}: first layout");
    let mut doc = first.0;
    let mut done = Vec::new();
    for step in 0..steps {
        let Some((next, kind)) = edit(&bytes, &doc, &mut rng) else {
            continue;
        };
        bytes = next;
        let cached = cache.run(|| lay(&bytes, markup));
        let full = lay(&bytes, markup);
        assert!(
            cached == full,
            "{name}: step {step} ({kind}): the incremental layout differs from the full one"
        );
        done.push(kind);
        doc = full.0;
    }
    let s = cache.stats();
    assert!(s.hits > s.misses, "{name}: the cache is used ({s:?})");
    done
}

#[test]
fn incremental_layout_equals_full_layout_after_random_edits() {
    let mut kinds = Vec::new();
    kinds.extend(check(
        "perf",
        perf_with_fields(12),
        24,
        0x9E37_79B9_7F4A_7C15,
        false,
    ));
    kinds.extend(check("thuyet-minh", thuyet_minh::document(), 16, 7, false));
    kinds.extend(check("columns", samples::columns(), 12, 11, false));
    kinds.extend(check("notes", samples::notes(), 12, 13, false));
    kinds.extend(check("objects", samples::objects(), 12, 17, false));
    kinds.extend(check("perf markup", perf_with_fields(4), 8, 19, true));
    for k in [
        "type",
        "delete",
        "enter",
        "bold",
        "list",
        "row",
        "page break",
    ] {
        assert!(kinds.contains(&k), "no {k} edit went through: {kinds:?}");
    }
}

#[test]
fn a_cached_layout_of_the_same_bytes_is_byte_for_byte_the_same() {
    let bytes = perf_with_fields(6);
    let cache = LayoutCache::new();
    let a = cache.run(|| lay(&bytes, false));
    let b = cache.run(|| lay(&bytes, false));
    assert_eq!(a, b);
    assert_eq!(a, lay(&bytes, false));
    assert!(a.1.applied, "the table of contents is refreshed");
    let s = cache.stats();
    assert!(s.hits >= s.misses, "{s:?}");
}

/// The first pages laid out alone are the full layout's first pages, with the same
/// fragments and headings; documents whose first pages depend on the page count decline.
#[test]
fn first_pages_are_the_full_layouts_first_pages() {
    use super::super::{layout_docx_first, ParagraphFragment};
    let o = LayoutOptions::default();
    let docs = [
        ("perf", perf_doc::package(perf_doc::body(10), "")),
        ("columns", samples::columns()),
        ("notes", samples::notes()),
        ("objects", samples::objects()),
    ];
    for (name, bytes) in docs {
        let full = super::layout(&bytes);
        for n in 1..=full.pages.len() + 1 {
            let first = layout_docx_first(&bytes, fonts(), &o, n)
                .unwrap()
                .unwrap_or_else(|| panic!("{name}: first pages declined"));
            if first.complete {
                assert_eq!(first.doc, full, "{name}: complete at {n}");
                assert!(n + 1 >= full.pages.len(), "{name}: complete at {n}");
                continue;
            }
            let k = n as u32;
            assert_eq!(first.doc.pages, full.pages[..n], "{name}: {n} pages");
            let on = |f: &&ParagraphFragment| f.page < k;
            let body = full.fragments.iter().filter(on);
            assert!(first.doc.fragments.iter().eq(body), "{name}: {n}");
            let stories = full.story_fragments.iter().filter(on);
            assert!(first.doc.story_fragments.iter().eq(stories), "{name}: {n}");
            let heads = full.headings.iter().filter(|h| h.page < k);
            assert!(first.doc.headings.iter().eq(heads), "{name}: {n}");
            assert_eq!(first.doc.texts, full.texts);
            assert!(first.estimate > k);
        }
    }
    // A page count in the footer, a table of contents: declined.
    let declined = |b: &[u8]| layout_docx_first(b, fonts(), &o, 1).unwrap().is_none();
    assert!(declined(&perf_with_fields(3)));
    assert!(declined(&thuyet_minh::document()));
}
