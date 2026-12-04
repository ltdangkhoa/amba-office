//! Stand-ins for content the renderer does not draw yet: a chart without a usable stored
//! picture, SmartArt, an embedded object. Each is a light box at the frame with a small chart
//! glyph, the object's kind and title, and a hint to open the file in PowerPoint, in the UI
//! language ([`super::SlideOptions::locale`]), so the space never looks empty.

use crate::verifier::xml::El;

use crate::color::Rgba;
use crate::display::{DisplayListBuilder, Rect, Stroke};
use crate::text::{layout_paragraph, Align, FontLibrary, Paragraph, ParagraphProps, RunStyle};

/// What a stand-in stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StandIn {
    Chart,
    SmartArt,
    Object,
}

impl StandIn {
    /// The kind of a graphic frame from its `a:graphicData/@uri`.
    pub fn of_uri(uri: &str) -> StandIn {
        if uri.ends_with("/chart") || uri.contains("chartex") {
            StandIn::Chart
        } else if uri.ends_with("/diagram") {
            StandIn::SmartArt
        } else {
            StandIn::Object
        }
    }

    /// Key of [`super::SlideDeck::fallbacks`].
    pub fn fallback_key(self) -> &'static str {
        match self {
            StandIn::Chart => "chart",
            StandIn::SmartArt | StandIn::Object => "graphicFrame",
        }
    }
}

/// The two lines of a slide stand-in: `<kind>: <title>` and the hint to open PowerPoint.
#[cfg(test)]
pub(crate) fn labels(kind: StandIn, title: Option<&str>, locale: &str) -> (String, String) {
    labels_in(kind, title, locale, "PowerPoint")
}

/// The two lines of a stand-in: `<kind>: <title>` and the hint to open the file in `app`.
pub(crate) fn labels_in(
    kind: StandIn,
    title: Option<&str>,
    locale: &str,
    app: &str,
) -> (String, String) {
    let lang = locale
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let (chart, smart, object, hint) = match lang.as_str() {
        "vi" => (
            "Biểu đồ",
            "SmartArt",
            "Đối tượng",
            format!("Mở bằng {app} để xem"),
        ),
        "ja" => (
            "グラフ",
            "SmartArt",
            "オブジェクト",
            format!("{app} で開いて表示します"),
        ),
        "ko" => (
            "차트",
            "SmartArt",
            "개체",
            format!("{app}에서 열어 확인하세요"),
        ),
        _ => (
            "Chart",
            "SmartArt",
            "Object",
            format!("Open in {app} to view"),
        ),
    };
    let name = match kind {
        StandIn::Chart => chart,
        StandIn::SmartArt => smart,
        StandIn::Object => object,
    };
    let first = match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("{name}: {t}"),
        None => name.to_string(),
    };
    (first, hint)
}

/// The title of a chart part (`c:chartSpace` or `cx:chartSpace`): its `c:title`, as rich text
/// or the cached text of a cell reference.
pub(crate) fn chart_title(root: &El) -> Option<String> {
    let title = root.child("chart")?.child("title")?;
    let tx = title.child("tx");
    let rich = tx.and_then(|t| t.child("rich"));
    let joined = |els: Vec<&El>| -> String {
        els.iter()
            .map(|t| t.text())
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_string()
    };
    let text = match rich {
        Some(r) => {
            let paras: Vec<String> = r
                .find_all("p")
                .into_iter()
                .map(|p| joined(p.find_all("t")))
                .filter(|s| !s.is_empty())
                .collect();
            if paras.is_empty() {
                joined(r.find_all("v"))
            } else {
                paras.join(" ")
            }
        }
        // `c:strRef/c:strCache/c:pt/c:v`
        None => tx.map(|t| joined(t.find_all("v"))).unwrap_or_default(),
    };
    Some(text).filter(|t| !t.is_empty())
}

const FILL: Rgba = Rgba::rgb(0xF3, 0xF5, 0xF9);
const LINE: Rgba = Rgba::rgb(0x9A, 0xA5, 0xB5);
const GLYPH: Rgba = Rgba::rgb(0xB4, 0xBF, 0xCF);
const TITLE: Rgba = Rgba::rgb(0x3A, 0x45, 0x55);
const HINT: Rgba = Rgba::rgb(0x6B, 0x72, 0x80);

/// Draws a stand-in in `r` (points) whose hint names `app`. Text that cannot be laid out is
/// left out; the box is always drawn.
pub(crate) fn paint_stand_in(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    r: Rect,
    kind: StandIn,
    title: Option<&str>,
    locale: &str,
    app: &str,
) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    b.fill_rect(r, FILL);
    b.stroke_rect(r, Stroke::new(1.0), LINE);
    let (first, hint) = labels_in(kind, title, locale, app);
    let size = (r.h / 12.0).clamp(9.0, 18.0);
    let width = (r.w - 16.0).max(1.0);
    let para = |text: &str, size: f32, color: Rgba, bold: bool| {
        let mut st = RunStyle::new("Noto Sans", size);
        st.color = color;
        st.bold = bold;
        Paragraph::plain(text, st).with_props(ParagraphProps {
            align: Align::Center,
            ..ParagraphProps::default()
        })
    };
    let head = layout_paragraph(fonts, &para(&first, size, TITLE, true), width).ok();
    let sub = layout_paragraph(fonts, &para(&hint, size * 0.8, HINT, false), width).ok();
    let gap = size * 0.4;
    let glyph_h = if r.h >= size * 7.0 { size * 2.2 } else { 0.0 };
    let text_h = head.as_ref().map_or(0.0, |l| l.height)
        + sub
            .as_ref()
            .filter(|_| r.h >= size * 4.0)
            .map_or(0.0, |l| l.height + gap);
    let total = glyph_h + if glyph_h > 0.0 { gap } else { 0.0 } + text_h;
    let mut y = r.y + ((r.h - total) / 2.0).max(4.0);
    b.push_clip_rect(r);
    if glyph_h > 0.0 {
        // Three bars on a base line.
        let bar = glyph_h / 3.2;
        let x0 = r.x + r.w / 2.0 - bar * 2.0;
        for (i, k) in [0.55f32, 1.0, 0.75].iter().enumerate() {
            let h = glyph_h * k;
            b.fill_rect(
                Rect::new(x0 + i as f32 * bar * 1.5, y + glyph_h - h, bar, h),
                GLYPH,
            );
        }
        y += glyph_h + gap;
    }
    if let Some(l) = &head {
        b.paragraph(l, r.x + 8.0, y);
        y += l.height + gap;
    }
    if let Some(l) = sub.as_ref().filter(|_| r.h >= size * 4.0) {
        b.paragraph(l, r.x + 8.0, y);
    }
    b.pop();
}
