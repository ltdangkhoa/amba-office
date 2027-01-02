//! Files whose XML is nested deeper than any program writes it. A tree of such a part is read, walked and
//! dropped one call in another, and a stack that ends takes the whole process with it.

use super::{parse, MAX_DEPTH};
use crate::delimited::{to_ods, DelimitedView, ViewOptions};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::pptx_layout::{layout_pptx, SlideOptions};
use crate::text::FontLibrary;
use crate::xlsx::test_support::part_replaced;

const DEEP: usize = 200_000;

/// On a stack as small as a thread of a host may have: 1 MB is what the first thread has on Windows.
fn on_a_small_stack(run: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(1 << 20);
    thread.spawn(run).unwrap().join().unwrap();
}

fn nested(tag: &str, inner: &str, times: usize) -> String {
    let name = tag.split(' ').next().unwrap();
    format!(
        "{}{inner}{}",
        format!("<{tag}>").repeat(times),
        format!("</{name}>").repeat(times)
    )
}

#[test]
fn a_part_is_read_down_to_the_limit() {
    on_a_small_stack(|| {
        let at =
            |depth| parse(nested("a", "", depth).as_bytes()).map(|d| d.root.find_all("a").len());
        assert_eq!(at(MAX_DEPTH), Ok(MAX_DEPTH));
        for depth in [MAX_DEPTH + 1, DEEP] {
            assert!(at(depth).unwrap_err().contains("nested deeper than"));
        }
    });
}

#[test]
fn a_document_nested_too_deep_is_refused() {
    on_a_small_stack(|| {
        let doc = crate::new_file::document().unwrap();
        let with = |xml: &str| {
            part_replaced(
                doc.clone(),
                "word/document.xml",
                "<w:body>",
                &format!("<w:body>{xml}"),
            )
        };
        let fonts = FontLibrary::bundled();
        let run = "<w:p><w:r><w:t>x</w:t></w:r></w:p>";
        for tag in ["w:sdt><w:sdtContent", "w:tbl><w:tr><w:tc"] {
            let close = |n: usize| {
                let names: Vec<&str> = tag.split("><").collect();
                let end: String = names.iter().rev().map(|n| format!("</{n}>")).collect();
                with(&format!(
                    "{}{run}{}",
                    format!("<{tag}>").repeat(n),
                    end.repeat(n)
                ))
            };
            layout_docx(&close(80), &fonts, &LayoutOptions::default()).unwrap();
            assert!(layout_docx(&close(DEEP / 2), &fonts, &LayoutOptions::default()).is_err());
            assert!(crate::docx::step_diff::body_blocks(&close(DEEP / 2)).is_err());
        }
    });
}

#[test]
fn a_deck_nested_too_deep_is_refused() {
    on_a_small_stack(|| {
        let deck = crate::new_file::deck().unwrap();
        let group = "p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"g\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/";
        let with = |n: usize| {
            let xml = format!(
                "{}{}",
                format!("<{group}>").repeat(n),
                "</p:grpSp>".repeat(n)
            );
            part_replaced(
                deck.clone(),
                "ppt/slides/slide1.xml",
                "</p:spTree>",
                &format!("{xml}</p:spTree>"),
            )
        };
        let fonts = FontLibrary::bundled();
        layout_pptx(&with(240), &fonts, &SlideOptions::default()).unwrap();
        // A slide that cannot be read is left out, as one with broken XML is.
        let shown = layout_pptx(&with(DEEP / 4), &fonts, &SlideOptions::default()).unwrap();
        assert_eq!(shown.slides.len(), 0);
        assert!(crate::pptx::shape_states::shape_states(&with(DEEP / 4)).is_err());
    });
}

#[test]
fn an_open_document_nested_too_deep_is_refused() {
    on_a_small_stack(|| {
        let view = DelimitedView::open(b"a,b\n1,2\n".to_vec(), &ViewOptions::default());
        let ods = to_ods(&view, None).unwrap();
        let with = |n| {
            let xml = nested("text:span", "x", n);
            part_replaced(
                ods.clone(),
                "content.xml",
                "<text:p>a</text:p>",
                &format!("<text:p>{xml}</text:p>"),
            )
        };
        crate::ods::to_xlsx(&with(200)).unwrap();
        assert!(crate::ods::to_xlsx(&with(DEEP)).is_err());
    });
}
