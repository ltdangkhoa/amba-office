//! Builds a small page as a display list (text, shapes, a clip, a transform, an opacity
//! group), round-trips it through the `AMBD` binary format, and writes it to a PNG.
//!
//! ```text
//! cargo run -p amba-office --example display_list [OUT.png]
//! ```
//!
//! Without an argument the PNG goes to the system temp directory. Only the fonts bundled in
//! the crate are used, so the image is the same on every machine.

use amba_office::color::Rgba;
use amba_office::display::{
    self, Affine, DisplayListBuilder, FillRule, LineCap, Path, Rect, Stroke,
};
use amba_office::text::{
    layout_paragraphs, Align, FontLibrary, Paragraph, ParagraphProps, RunStyle,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = FontLibrary::bundled();
    let (width, height) = (420.0, 300.0); // points
    let body = RunStyle::new("Noto Sans", 11.0);

    let paragraphs = [
        Paragraph::plain(
            "Báo cáo kết quả kinh doanh",
            RunStyle {
                size_pt: 16.0,
                ..body.clone()
            }
            .bold(),
        )
        .with_props(ParagraphProps {
            align: Align::Center,
            space_after: 6.0,
            ..ParagraphProps::default()
        }),
        Paragraph::plain(
            "Doanh thu thuần năm 2025 tăng 18% so với năm trước, chủ yếu nhờ mở rộng thị trường \
             miền Trung và kiểm soát tốt chi phí bán hàng.",
            body.clone(),
        )
        .with_props(ParagraphProps {
            align: Align::Justify,
            ..ParagraphProps::default()
        }),
    ];
    let laid = layout_paragraphs(&fonts, &paragraphs, width - 40.0)?;

    let mut b = DisplayListBuilder::new(width, height);
    b.fill_rect(Rect::new(0.0, 0.0, width, height), Rgba::WHITE);
    let text_height = b.paragraphs(&laid, 20.0, 20.0);

    // A small bar chart inside a clipped, translated frame.
    let frame = Rect::new(
        20.0,
        30.0 + text_height,
        width - 40.0,
        height - 50.0 - text_height,
    );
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
    let list = b.finish();

    let bytes = display::encode(&list);
    let back = display::decode(&bytes)?;
    assert_eq!(back, list);
    println!(
        "{} items, {} font(s), {} bytes as AMBD v1",
        list.items.len(),
        list.fonts.len(),
        bytes.len()
    );

    let png = display::render_png(&back, &fonts, 2.0)?;
    let out = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("amba-display-list.png"));
    std::fs::write(&out, png)?;
    println!("wrote {}", out.display());
    Ok(())
}
