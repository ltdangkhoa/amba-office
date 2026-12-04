//! Encode, decode and raster time of an A4 page of text.
//!
//! `cargo test --release -p amba-office display_list_bench -- --ignored --nocapture`

use std::time::Instant;

use super::*;
use crate::text::{layout_paragraphs, Align, Paragraph, ParagraphProps, RunStyle};

const PARA: &str =
    "Báo cáo tài chính hợp nhất cho năm tài chính kết thúc ngày 31 tháng 12 năm 2025 \
    được lập theo Chuẩn mực kế toán Việt Nam, Chế độ kế toán doanh nghiệp Việt Nam và các quy định \
    pháp lý có liên quan đến việc lập và trình bày báo cáo tài chính hợp nhất. Doanh thu thuần đạt \
    1.234.567.890 đồng, tăng so với năm trước nhờ mở rộng thị trường và kiểm soát chi phí.";

/// An A4 page (595 × 842 pt, 2 cm margins) filled with justified 11 pt Vietnamese text.
pub(super) fn a4_page() -> DisplayList {
    let props = ParagraphProps {
        align: Align::Justify,
        first_line: 28.0,
        space_after: 6.0,
        ..ParagraphProps::default()
    };
    let paras: Vec<Paragraph> = (0..9)
        .map(|_| Paragraph::plain(PARA, RunStyle::new("Noto Sans", 11.0)).with_props(props.clone()))
        .collect();
    let laid = layout_paragraphs(&lib(), &paras, 481.9).unwrap();
    let mut b = DisplayListBuilder::new(595.0, 842.0);
    b.fill_rect(Rect::new(0.0, 0.0, 595.0, 842.0), Rgba::WHITE);
    let h = b.paragraphs(&laid, 56.7, 56.7);
    assert!(h > 600.0 && h < 760.0, "page height {h}");
    b.finish()
}

#[test]
#[ignore]
fn display_list_bench() {
    let list = a4_page();
    let runs = list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Glyphs(_)))
        .count();
    let glyphs: usize = list
        .items
        .iter()
        .map(|i| {
            if let Item::Glyphs(r) = i {
                r.glyphs.len()
            } else {
                0
            }
        })
        .sum();
    let n = 200;
    let t = Instant::now();
    let mut bytes = Vec::new();
    for _ in 0..n {
        bytes = std::hint::black_box(encode(&list));
    }
    let enc = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(decode(&bytes).unwrap());
    }
    let dec = t.elapsed() / n;
    let fonts = lib();
    let mut raster = Vec::new();
    for scale in [1.0f32, 2.0] {
        let t = Instant::now();
        for _ in 0..5 {
            std::hint::black_box(render_pixmap(&list, &fonts, scale).unwrap());
        }
        raster.push(t.elapsed() / 5);
    }
    eprintln!(
        "display list bench (A4 text page): {} items, {runs} glyph runs, {glyphs} glyphs, {} bytes; \
         encode {enc:.2?}, decode {dec:.2?}, raster 1x {:.2?}, 2x {:.2?}",
        list.items.len(),
        bytes.len(),
        raster[0],
        raster[1]
    );
}

#[test]
fn bench_page_round_trips() {
    let list = a4_page();
    assert_eq!(decode(&encode(&list)).unwrap(), list);
}
