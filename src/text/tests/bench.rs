//! Layout throughput on ~100 A4 pages of Vietnamese prose.
//!
//! `cargo test --release -p amba-office text_layout_bench -- --ignored --nocapture`

use std::time::Instant;

use super::*;

const WORDS: &[&str] = &[
    "báo",
    "cáo",
    "tài",
    "chính",
    "hợp",
    "nhất",
    "doanh",
    "nghiệp",
    "kế",
    "toán",
    "kiểm",
    "soát",
    "nội",
    "bộ",
    "thuyết",
    "minh",
    "khoản",
    "mục",
    "phải",
    "thu",
    "khách",
    "hàng",
    "giá",
    "vốn",
    "lợi",
    "nhuận",
    "trước",
    "thuế",
    "thu",
    "nhập",
    "hoãn",
    "lại",
    "được",
    "ghi",
    "nhận",
    "theo",
    "nguyên",
    "tắc",
    "thận",
    "trọng",
    "chi",
    "phí",
    "trả",
    "trước",
    "dài",
    "hạn",
    "tổng",
    "cộng",
    "tăng",
    "giảm",
    "trong",
    "năm",
    "2025",
    "31/12/2025",
    "1.234.567.890",
    "đồng",
    "Việt",
    "Nam",
    "(VND)",
    "Công",
    "ty",
    "mẹ",
    "con",
    "liên",
    "kết",
];

/// Deterministic pseudo-random paragraphs (xorshift), 60–140 words each.
fn paragraphs(n: usize) -> Vec<Paragraph> {
    let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    (0..n)
        .map(|_| {
            let words = 60 + (next() % 80) as usize;
            let mut t = String::new();
            for i in 0..words {
                if i > 0 {
                    t.push(' ');
                }
                t.push_str(WORDS[(next() % WORDS.len() as u64) as usize]);
            }
            t.push('.');
            let props = ParagraphProps {
                align: Align::Justify,
                first_line: 28.0,
                space_after: 6.0,
                ..ParagraphProps::default()
            };
            Paragraph::plain(t, noto(11.0)).with_props(props)
        })
        .collect()
}

#[test]
#[ignore]
fn text_layout_bench() {
    let lib = lib();
    // An A4 page with 2 cm margins holds ~48 lines of 11 pt text, ~6 such paragraphs.
    let t = Instant::now();
    for _ in 0..100 {
        std::hint::black_box(lib.face(FaceId(0), Some(400.0)));
    }
    eprintln!("face parse: {:.2?} each", t.elapsed() / 100);
    let paras = paragraphs(750);
    let chars: usize = paras.iter().map(|p| p.runs[0].text.chars().count()).sum();
    let t = Instant::now();
    let laid = layout_paragraphs(&lib, &paras, 481.9).unwrap();
    let took = t.elapsed();
    let lines: usize = laid.iter().map(|l| l.lines.len()).sum();
    let height: f32 = laid.iter().map(|l| l.height).sum();
    eprintln!(
        "text layout bench: {} paragraphs, {chars} chars, {lines} lines, {:.0} pages of 742 pt, in {took:.2?} ({:.1} µs/line)",
        paras.len(),
        height / 742.0,
        took.as_secs_f64() * 1e6 / lines as f64
    );
    assert!(height / 742.0 > 90.0);
}

#[test]
fn bench_corpus_lays_out() {
    let laid = layout_paragraphs(&lib(), &paragraphs(3), 481.9).unwrap();
    assert!(laid.iter().all(|l| l.lines.len() >= 3));
}
