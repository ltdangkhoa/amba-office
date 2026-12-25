//! VML WordArt (`v:textpath`): a classic watermark or text effect. Its `fillcolor` colours
//! the letters, not the shape's box, so the box is neither filled nor outlined. The text is
//! drawn as one line in the fill colour at the `v:fill` opacity, with the `v:textpath`
//! font, centred in the box and turned by the `rotation` style. With `fitshape`/`fitpath`
//! the font is scaled so the line fills the box (keeping its proportions).

use super::super::drawing::FloatContent;
use super::super::props::{ParaFmt, RunFmt};
use super::super::read::{Block, Inline, Para};
use super::super::stack::{draw_stack, stack, StackCtx, StackItem};
use super::{attr, flag, fraction, length, style, Src};
use crate::color::Rgba;
use crate::display::{Affine, DisplayListBuilder, Rect};
use crate::text::Align;

/// Most characters drawn.
const MAX_CHARS: usize = 512;
/// Word's largest font size, points.
const MAX_SIZE: f32 = 1638.0;

/// The text of a WordArt shape.
#[derive(Clone, Debug)]
pub(crate) struct WordArt {
    pub text: String,
    pub fmt: RunFmt,
    /// Clockwise rotation about the box centre, degrees.
    pub rot: f32,
    /// Scale the font so the line fills the box.
    pub fit: bool,
}

/// Whether the shape is WordArt: a text preset (`o:spt` 136 to 175) or a `v:textpath`
/// that is on or carries a string.
pub(super) fn is_word_art(src: &Src<'_>) -> bool {
    let on = |e: &crate::verifier::xml::El| {
        attr(e, "on").and_then(flag) == Some(true) || attr(e, "string").is_some()
    };
    matches!(src.spt(), Some(136..=175))
        || src.e.child("textpath").is_some_and(on)
        || src.ty.and_then(|t| t.child("textpath")).is_some_and(on)
}

/// The content of a WordArt shape whose letters are filled with `fill`; `None` without
/// text or fill.
pub(super) fn content(src: &Src<'_>, fill: Option<Rgba>) -> Option<FloatContent> {
    let tp = src.e.child("textpath")?;
    let text: String = attr(tp, "string")?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_CHARS)
        .collect();
    let fill = fill?;
    if text.trim().is_empty() {
        return None;
    }
    let opacity = src
        .child("fill")
        .and_then(|f| attr(f, "opacity"))
        .and_then(fraction)
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let alpha = (f32::from(fill.a()) * opacity).round() as u32;
    let css = style(tp);
    let mut fmt = RunFmt {
        color: Some(Rgba((fill.0 & !0xFF) | alpha)),
        size: 36.0,
        ..RunFmt::default()
    };
    if let Some(f) = css.get("font-family") {
        let f = f.trim().trim_matches(|c| c == '"' || c == '\'').trim();
        if !f.is_empty() {
            fmt.font = f.to_string();
        }
    }
    if let Some(s) = css.get("font-size").and_then(|v| length(v)) {
        fmt.size = s.clamp(1.0, MAX_SIZE);
    }
    fmt.bold = css.get("font-weight").is_some_and(|w| w == "bold");
    fmt.italic = css.get("font-style").is_some_and(|s| s == "italic");
    // On the shape's `v:textpath` or its shapetype's.
    let type_tp = src.ty.and_then(|t| t.child("textpath"));
    let fit = [Some(tp), type_tp]
        .into_iter()
        .flatten()
        .flat_map(|t| [attr(t, "fitpath"), attr(t, "fitshape")])
        .flatten()
        .any(|v| flag(v) == Some(true));
    let rot = style(src.e)
        .get("rotation")
        .and_then(|v| match v.trim().strip_suffix("fd") {
            // `fd`: 1/65536 degree.
            Some(n) => n.trim().parse::<f32>().ok().map(|n| n / 65536.0),
            None => v.trim().parse::<f32>().ok(),
        })
        .filter(|r| r.is_finite())
        .map_or(0.0, |r| r.rem_euclid(360.0));
    Some(FloatContent::WordArt(Box::new(WordArt {
        text,
        fmt,
        rot,
        fit,
    })))
}

/// One centred line of `wa`'s text at `size`.
fn line(wa: &WordArt, size: f32) -> Vec<Block> {
    let fmt = RunFmt {
        size,
        ..wa.fmt.clone()
    };
    vec![Block::Para(Box::new(Para {
        id: None,
        sid: None,
        fmt: ParaFmt {
            align: Align::Center,
            widow_control: false,
            ..ParaFmt::default()
        },
        mark: fmt.clone(),
        style: None,
        label: None,
        inlines: vec![Inline::Text(wa.text.clone(), fmt)],
        heading: None,
        section_end: None,
        bars: Vec::new(),
        bar_all: false,
        text_map: Default::default(),
    }))]
}

/// The width of the first line of laid-out `items`.
fn natural_width(items: &[StackItem]) -> Option<f32> {
    match items.first()? {
        StackItem::Para(m, _) => Some(m.laid.first()?.lines.first()?.width_used),
        StackItem::Table(..) => None,
    }
}

/// Draws the WordArt text centred in `rect`.
pub(crate) fn draw(b: &mut DisplayListBuilder, ctx: &StackCtx<'_>, wa: &WordArt, rect: Rect) {
    // Wide enough that the line never wraps; it is centred, so only its middle matters.
    let wide = (rect.w * 4.0).max(4000.0);
    let lay = |size: f32| stack(ctx.fonts, &line(wa, size), wide, ctx.default_tab, ctx.field);
    let mut size = wa.fmt.size;
    if wa.fit {
        if let Ok((items, h)) = lay(size) {
            let w = natural_width(&items).unwrap_or(0.0);
            let k = (rect.w / w).min(rect.h / h);
            if k.is_finite() && k > 0.0 {
                size = (size * k).clamp(1.0, MAX_SIZE);
            }
        }
    }
    let Ok((items, h)) = lay(size) else {
        return;
    };
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let turned = wa.rot != 0.0;
    if turned {
        b.push_transform(
            Affine::translate(cx, cy)
                .then_after(Affine::rotate(wa.rot).then_after(Affine::translate(-cx, -cy))),
        );
    }
    let mut nested = Vec::new();
    draw_stack(b, ctx, &items, cx - wide / 2.0, cy - h / 2.0, &mut nested);
    if turned {
        b.pop();
    }
}
