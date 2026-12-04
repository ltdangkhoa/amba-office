//! Builds two pages as display lists (justified Vietnamese text in regular, bold and italic,
//! shapes, a clip, a transform, an opacity group, a cropped image) and writes them as a PDF
//! whose text can be selected and copied.
//!
//! ```text
//! cargo run -p amba-office --example display_pdf [OUT.pdf]
//! ```
//!
//! Without an argument the PDF goes to the system temp directory. Only the fonts bundled in
//! the crate are used, so the file is the same, byte for byte, on every machine.

use amba_office::color::Rgba;
use amba_office::display::pdf::{render_pdf, PdfOptions};
use amba_office::display::{
    Affine, DisplayList, DisplayListBuilder, FillRule, LineCap, Path, Rect, Stroke,
};
use amba_office::text::{
    layout_paragraphs, Align, FontLibrary, Paragraph, ParagraphProps, RunStyle,
};

const BODY: &str =
    "Doanh thu thuần năm 2025 tăng 18% so với năm trước, chủ yếu nhờ mở rộng thị trường \
    miền Trung và kiểm soát tốt chi phí bán hàng. Lợi nhuận sau thuế đạt mức cao nhất kể từ khi \
    thành lập; Hội đồng quản trị đề xuất chia cổ tức bằng tiền mặt với tỷ lệ 12%.";

fn text_page(fonts: &FontLibrary) -> Result<DisplayList, Box<dyn std::error::Error>> {
    let (width, height) = (595.0, 842.0); // A4, points
    let body = RunStyle::new("Noto Sans", 11.0);
    let justify = ParagraphProps {
        align: Align::Justify,
        space_after: 8.0,
        ..ParagraphProps::default()
    };
    let paragraphs = [
        Paragraph::plain(
            "Báo cáo kết quả kinh doanh",
            RunStyle {
                size_pt: 18.0,
                ..body.clone()
            }
            .bold(),
        )
        .with_props(ParagraphProps {
            align: Align::Center,
            space_after: 12.0,
            ..ParagraphProps::default()
        }),
        Paragraph::plain(BODY, body.clone()).with_props(justify.clone()),
        Paragraph::plain("Ghi chú: ", body.clone().italic())
            .with_run("số liệu đã được kiểm toán, ", body.clone())
            .with_run("đơn vị tính: triệu đồng.", body.clone().bold())
            .with_props(justify),
    ];
    let laid = layout_paragraphs(fonts, &paragraphs, width - 2.0 * 56.7)?;
    let mut b = DisplayListBuilder::new(width, height);
    b.fill_rect(Rect::new(0.0, 0.0, width, height), Rgba::WHITE);
    b.paragraphs(&laid, 56.7, 56.7);
    Ok(b.finish())
}

fn chart_page() -> DisplayList {
    let (width, height) = (420.0, 300.0);
    let mut b = DisplayListBuilder::new(width, height);
    b.fill_rect(
        Rect::new(0.0, 0.0, width, height),
        Rgba::rgb(0xFA, 0xFA, 0xF5),
    );
    let frame = Rect::new(20.0, 40.0, width - 40.0, height - 60.0);
    b.stroke_rect(frame, Stroke::new(0.75), Rgba::rgb(0x80, 0x80, 0x80));
    b.push_clip_rect(frame);
    b.push_transform(Affine::translate(frame.x, frame.bottom()));
    let bars = [0.45, 0.62, 0.58, 0.81, 0.95];
    for (i, v) in bars.iter().enumerate() {
        let h = v * (frame.h - 10.0);
        b.fill_rect(
            Rect::new(20.0 + i as f32 * 70.0, -h, 40.0, h),
            Rgba::rgb(0x1F, 0x4E, 0x79),
        );
    }
    let trend = bars.iter().enumerate().fold(Path::new(), |p, (i, v)| {
        let (x, y) = (40.0 + i as f32 * 70.0, -v * (frame.h - 10.0) - 6.0);
        if i == 0 {
            p.move_to(x, y)
        } else {
            p.line_to(x, y)
        }
    });
    b.stroke_path(
        trend,
        Stroke {
            cap: LineCap::Round,
            ..Stroke::new(2.0).with_dash(vec![5.0, 3.0], 0.0)
        },
        Rgba::rgb(0xC0, 0, 0),
    );
    b.pop();
    b.pop();

    // A translucent badge: the circle and its outline composite once, at 60%.
    b.push_opacity(0.6);
    b.fill_path(
        Path::ellipse(Rect::new(width - 70.0, 8.0, 50.0, 50.0)),
        FillRule::NonZero,
        Rgba::rgb(0xFF, 0xC0, 0),
    );
    b.stroke_path(
        Path::ellipse(Rect::new(width - 70.0, 8.0, 50.0, 50.0)),
        Stroke::new(3.0),
        Rgba::rgb(0xC0, 0x60, 0),
    );
    b.pop();

    // A 2 × 2 checker image, its left half drawn into a 30 × 30 square.
    let mut pm = tiny_skia::Pixmap::new(2, 2).expect("2 × 2 pixmap");
    pm.fill(tiny_skia::Color::from_rgba8(0x1F, 0x4E, 0x79, 255));
    pm.pixels_mut()[0] = tiny_skia::ColorU8::from_rgba(0xFF, 0xC0, 0, 255).premultiply();
    pm.pixels_mut()[3] = tiny_skia::ColorU8::from_rgba(0xFF, 0xC0, 0, 255).premultiply();
    let png = pm.encode_png().expect("PNG encoding");
    let img = b.image("image/png", &png);
    b.draw_image(
        img,
        Rect::new(20.0, 5.0, 30.0, 30.0),
        Some(Rect::new(0.0, 0.0, 0.5, 1.0)),
    );
    b.finish()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = FontLibrary::bundled();
    let pages = [text_page(&fonts)?, chart_page()];
    let options = PdfOptions::default()
        .with_title("Báo cáo kết quả kinh doanh")
        .with_lang("vi");
    let pdf = render_pdf(&[&pages[0], &pages[1]], &fonts, &options)?;
    let out = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("amba-display.pdf"));
    std::fs::write(&out, &pdf)?;
    println!(
        "wrote {} ({} pages, {} bytes)",
        out.display(),
        pages.len(),
        pdf.len()
    );
    Ok(())
}
