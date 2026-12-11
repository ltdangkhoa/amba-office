//! Parity fixtures for the host app's TypeScript `AMBD` decoder (TASK-769): the golden files
//! decoded here and dumped as JSON in the shape of the TypeScript model
//! (`src/components/office/display/ambd.ts`), plus a table of `DisplayList::hit` cases. The
//! TypeScript specs decode the same `.bin` files and deep-compare against these dumps.
//!
//! Numbers are written as the exact `f64` value of each `f32`, which is what a `DataView`
//! `getFloat32` returns. `AMBA_UPDATE_DISPLAY_GOLDEN=1` rewrites the dumps after a deliberate
//! change; otherwise a stale dump fails the test.

use serde_json::{json, Value};

use super::*;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");

fn n(v: f32) -> Value {
    json!(v as f64)
}

fn rect(r: &Rect) -> Value {
    json!({ "x": n(r.x), "y": n(r.y), "w": n(r.w), "h": n(r.h) })
}

fn rule(r: FillRule) -> &'static str {
    match r {
        FillRule::NonZero => "nonzero",
        FillRule::EvenOdd => "evenodd",
    }
}

fn path(p: &Path) -> Value {
    Value::Array(
        p.cmds
            .iter()
            .map(|c| match *c {
                PathCmd::MoveTo(x, y) => json!({ "op": "moveTo", "x": n(x), "y": n(y) }),
                PathCmd::LineTo(x, y) => json!({ "op": "lineTo", "x": n(x), "y": n(y) }),
                PathCmd::QuadTo(x1, y1, x, y) => json!({ "op": "quadTo", "x1": n(x1), "y1": n(y1), "x": n(x), "y": n(y) }),
                PathCmd::CubicTo(x1, y1, x2, y2, x, y) => json!({
                    "op": "cubicTo", "x1": n(x1), "y1": n(y1), "x2": n(x2), "y2": n(y2), "x": n(x), "y": n(y)
                }),
                PathCmd::Close => json!({ "op": "close" }),
            })
            .collect(),
    )
}

fn stroke(s: &Stroke) -> Value {
    let cap = match s.cap {
        LineCap::Butt => "butt",
        LineCap::Round => "round",
        LineCap::Square => "square",
    };
    let join = match s.join {
        LineJoin::Miter => "miter",
        LineJoin::Round => "round",
        LineJoin::Bevel => "bevel",
    };
    json!({
        "width": n(s.width),
        "cap": cap,
        "join": join,
        "miterLimit": n(s.miter_limit),
        "dashOffset": n(s.dash_offset),
        "dash": s.dash.iter().map(|d| n(*d)).collect::<Vec<_>>(),
    })
}

fn item(item: &Item) -> Value {
    match item {
        Item::FillRect { rect: r, color } => {
            json!({ "kind": "fillRect", "rect": rect(r), "color": color.0 })
        }
        Item::StrokeRect {
            rect: r,
            stroke: s,
            color,
        } => {
            json!({ "kind": "strokeRect", "rect": rect(r), "color": color.0, "stroke": stroke(s) })
        }
        Item::FillPath {
            path: p,
            rule: fr,
            color,
        } => {
            json!({ "kind": "fillPath", "color": color.0, "rule": rule(*fr), "path": path(p) })
        }
        Item::StrokePath {
            path: p,
            stroke: s,
            color,
        } => {
            json!({ "kind": "strokePath", "color": color.0, "stroke": stroke(s), "path": path(p) })
        }
        Item::Glyphs(run) => json!({
            "kind": "glyphs",
            "font": run.font.0,
            "size": n(run.size),
            "color": run.color.0,
            "x": n(run.x),
            "y": n(run.y),
            "letterSpacing": n(run.letter_spacing),
            "text": run.text,
            "glyphs": run.glyphs.iter().map(|g| json!({ "id": g.id, "x": n(g.x), "y": n(g.y) })).collect::<Vec<_>>(),
        }),
        Item::Image { image, dest, crop } => json!({
            "kind": "image",
            "image": image.0,
            "dest": rect(dest),
            "crop": crop.as_ref().map(rect),
        }),
        Item::PushClip(Clip::Rect(r)) => json!({ "kind": "pushClipRect", "rect": rect(r) }),
        Item::PushClip(Clip::Path(p, fr)) => {
            json!({ "kind": "pushClipPath", "rule": rule(*fr), "path": path(p) })
        }
        Item::PushTransform(t) => json!({
            "kind": "pushTransform",
            "transform": { "a": n(t.a), "b": n(t.b), "c": n(t.c), "d": n(t.d), "e": n(t.e), "f": n(t.f) },
        }),
        Item::PushOpacity(a) => json!({ "kind": "pushOpacity", "opacity": n(*a) }),
        Item::Pop => json!({ "kind": "pop" }),
        Item::Shadow {
            path: p,
            rule: fr,
            dx,
            dy,
            blur,
            color,
        } => json!({
            "kind": "shadow", "color": color.0, "rule": rule(*fr),
            "dx": n(*dx), "dy": n(*dy), "blur": n(*blur), "path": path(p)
        }),
    }
}

fn dump_font(f: &crate::text::ResolvedFont) -> Value {
    json!({
        "family": f.family,
        "weight": f.weight,
        "italic": f.italic,
        "syntheticBold": f.synthetic_bold,
        "syntheticItalic": f.synthetic_italic,
        "face": f.face.0,
        "wght": f.wght.map(n),
    })
}

/// The decoded list in the TypeScript model's shape.
fn dump(list: &DisplayList, version: u16) -> Value {
    json!({
        "version": version,
        "width": n(list.width),
        "height": n(list.height),
        "fonts": list.fonts.iter().map(dump_font).collect::<Vec<_>>(),
        "images": list.images.iter().map(|i| json!({ "mime": i.mime, "data": i.data })).collect::<Vec<_>>(),
        "items": list.items.iter().map(item).collect::<Vec<_>>(),
        "regions": list.regions.iter().map(|r| json!({
            "rect": rect(&r.rect),
            "location": serde_json::to_value(&r.location).unwrap(),
        })).collect::<Vec<_>>(),
    })
}

/// Probe points for `DisplayList::hit`: every region's corners, just inside its far edges,
/// its centre, and points off the page.
fn hit_cases(list: &DisplayList) -> Value {
    let mut pts: Vec<(f32, f32)> = vec![
        (-1.0, -1.0),
        (list.width, 10.0),
        (10.0, list.height),
        (0.0, 0.0),
    ];
    for r in &list.regions {
        let (x1, y1) = (r.rect.right(), r.rect.bottom());
        pts.extend([
            (r.rect.x, r.rect.y),
            (x1, r.rect.y),
            (r.rect.x, y1),
            (x1, y1),
            (x1 - 0.25, y1 - 0.25),
            (r.rect.x + r.rect.w / 2.0, r.rect.y + r.rect.h / 2.0),
            (r.rect.x - 0.25, r.rect.y + 1.0),
        ]);
    }
    Value::Array(
        pts.into_iter()
            .map(|(x, y)| {
                let location = list
                    .hit(x, y)
                    .map(|l| serde_json::to_value(l).unwrap())
                    .unwrap_or(Value::Null);
                json!({ "x": n(x), "y": n(y), "location": location })
            })
            .collect(),
    )
}

/// `css_font` outputs for sizes that probe its rounding (`{:.3}` rounds exact ties to even)
/// and a family that needs escaping.
fn css_font_cases() -> Value {
    let mut quoted = noto(true);
    quoted.family = "Ti\\ếng \"Việt\"".into();
    quoted.italic = true;
    let mut out = Vec::new();
    for font in [noto(false), quoted] {
        for size in [
            12.0f32, 7.15, 0.0625, 10.0625, 0.1875, 2.0005, 11.5, 0.0001, 100.0005, 13.3333,
        ] {
            out.push(
                json!({ "font": dump_font(&font), "size": n(size), "css": css_font(&font, size) }),
            );
        }
    }
    Value::Array(out)
}

fn check(name: &str, value: Value) {
    let path = std::path::PathBuf::from(format!("{DIR}{name}"));
    let text = serde_json::to_string_pretty(&value).unwrap() + "\n";
    if std::env::var_os("AMBA_UPDATE_DISPLAY_GOLDEN").is_some() || !path.exists() {
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        on_disk, text,
        "{name} is stale; run with AMBA_UPDATE_DISPLAY_GOLDEN=1 and commit it"
    );
}

#[test]
fn golden_dumps_for_the_typescript_decoder_are_current() {
    for (bin, json_name) in [
        ("display_v1.bin", "display_v1.json"),
        ("display_v2.bin", "display_v2.json"),
        ("display_v3.bin", "display_v3.json"),
    ] {
        let bytes = std::fs::read(format!("{DIR}{bin}")).unwrap();
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        let list = decode(&bytes).unwrap();
        let mut value = json!({ "list": dump(&list, version) });
        if list.regions.is_empty() {
            value["cssFont"] = css_font_cases();
        } else {
            value["hits"] = hit_cases(&list);
        }
        check(json_name, value);
    }
}
