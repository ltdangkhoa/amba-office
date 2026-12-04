//! Lays out a few paragraphs with `amba_office::text` and writes them to a PNG.
//!
//! ```text
//! cargo run -p amba-office --example text_layout [OUT.png]
//! ```
//!
//! Without an argument the PNG goes to the system temp directory. Only the fonts bundled in
//! the crate are used, so the image is the same on every machine.

use amba_office::color::Rgba;
use amba_office::text::{
    layout_paragraphs, render_png, Align, Baseline, FontLibrary, LineSpacing, Paragraph,
    ParagraphProps, RunStyle, TabKind, TabLeader, TabStop,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = FontLibrary::bundled();
    let body = RunStyle::new("Calibri", 11.0); // resolves to the bundled Carlito (Noto Sans without `bundled-fonts`)
    let width = 420.0; // points

    let title = Paragraph::plain(
        "Thuyết minh báo cáo tài chính hợp nhất",
        RunStyle {
            size_pt: 16.0,
            ..body.clone()
        }
        .bold(),
    )
    .with_props(ParagraphProps {
        align: Align::Center,
        space_after: 8.0,
        ..ParagraphProps::default()
    });

    let justified = Paragraph::plain(
        "Báo cáo tài chính hợp nhất cho năm tài chính kết thúc ngày 31 tháng 12 năm 2025 được lập theo \
         Chuẩn mực kế toán Việt Nam, Chế độ kế toán doanh nghiệp Việt Nam và các quy định pháp lý có liên \
         quan đến việc lập và trình bày báo cáo tài chính hợp nhất.",
        body.clone(),
    )
    .with_props(ParagraphProps {
        align: Align::Justify,
        first_line: 24.0,
        line_spacing: LineSpacing::Multiple(1.15),
        space_after: 6.0,
        ..ParagraphProps::default()
    });

    let toc_tabs = vec![TabStop::new(width, TabKind::Right).with_leader(TabLeader::Dot)];
    let toc = |text: &str| {
        Paragraph::plain(text, body.clone()).with_props(ParagraphProps {
            tabs: toc_tabs.clone(),
            ..ParagraphProps::default()
        })
    };

    let numbers = Paragraph::plain(
        "Doanh thu thuần\t1.234.567.890,12\nGiá vốn hàng bán\t(987.654,3)",
        body.clone(),
    )
    .with_props(ParagraphProps {
        tabs: vec![TabStop::new(320.0, TabKind::Decimal)],
        decimal_separator: ',',
        space_before: 6.0,
        ..ParagraphProps::default()
    });

    let styled = Paragraph::default()
        .with_run("H", body.clone())
        .with_run(
            "2",
            RunStyle {
                baseline: Baseline::Sub,
                ..body.clone()
            },
        )
        .with_run("O, m", body.clone())
        .with_run(
            "2",
            RunStyle {
                baseline: Baseline::Super,
                ..body.clone()
            },
        )
        .with_run(" — ", body.clone())
        .with_run(
            "đã kiểm toán",
            RunStyle {
                highlight: Some(Rgba::rgb(255, 240, 120)),
                ..body.clone()
            },
        )
        .with_run(", ", body.clone())
        .with_run(
            "số cũ",
            RunStyle {
                strike: true,
                color: Rgba::rgb(200, 30, 30),
                ..body.clone()
            },
        )
        .with_run(", ", body.clone())
        .with_run(
            "ghi chú",
            RunStyle {
                underline: true,
                ..body.clone().italic()
            },
        )
        .with_run(" và ", body.clone())
        .with_run("Fira Mono", RunStyle::new("Fira Mono", 10.0))
        .with_props(ParagraphProps {
            space_before: 6.0,
            ..ParagraphProps::default()
        });

    let paragraphs = [
        title,
        justified,
        toc("1.  Đặc điểm hoạt động\t5"),
        toc("2.  Cơ sở lập báo cáo tài chính hợp nhất\t7"),
        numbers,
        styled,
    ];
    let laid = layout_paragraphs(&fonts, &paragraphs, width)?;
    for (i, p) in laid.iter().enumerate() {
        println!(
            "paragraph {i}: {} line(s), {:.2} pt tall",
            p.lines.len(),
            p.height
        );
    }

    let png = render_png(&fonts, &laid, width, 2.0)?;
    let out = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("amba-text-layout.png"));
    std::fs::write(&out, png)?;
    println!("wrote {}", out.display());
    Ok(())
}
