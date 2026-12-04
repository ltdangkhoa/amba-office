//! DrawingML colours shared by slides, charts and drawings: colour elements (`a:srgbClr`,
//! `a:schemeClr`, `a:sysClr`, `a:prstClr`, `a:scrgbClr`, `a:hslClr`) and their transforms
//! (`lumMod`/`lumOff`, `satMod`/`satOff`, `hueMod`/`hueOff`, `tint`, `shade`, `alpha*`).
//! Scheme colour names are resolved by the caller (a slide's theme and colour map, a
//! workbook's theme).

use crate::verifier::xml::El;

use crate::color::Rgba;

/// Maps a scheme colour name (`accent1`, `tx1`, …) to a colour.
pub(crate) type SchemeFn<'a> = &'a dyn Fn(&str) -> Option<Rgba>;

/// Resolves a colour element with its transforms; `scheme` maps scheme names to colours.
pub(crate) fn resolve(c: &El, scheme: SchemeFn<'_>) -> Option<Rgba> {
    base_color(c, Some(scheme)).map(|base| transform(base, c))
}

/// Whether `e` is a DrawingML colour element.
pub(crate) fn is_color(e: &El) -> bool {
    matches!(
        e.local(),
        "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr" | "hslClr"
    )
}

fn pct(e: &El) -> Option<f64> {
    e.get("val")?.parse::<f64>().ok().map(|v| v / 100_000.0)
}

/// The base colour of a colour element before its transforms; `scheme` resolves
/// `a:schemeClr` names (without it, scheme colours are `None`).
pub(crate) fn base_color(c: &El, scheme: Option<SchemeFn<'_>>) -> Option<Rgba> {
    match c.local() {
        "srgbClr" => Rgba::from_hex(c.get("val")?),
        "sysClr" => c
            .get("lastClr")
            .and_then(Rgba::from_hex)
            .or(match c.get("val") {
                Some("window") => Some(Rgba::WHITE),
                Some(_) => Some(Rgba::BLACK),
                None => None,
            }),
        "schemeClr" => scheme?(c.get("val")?),
        "prstClr" => preset(c.get("val")?),
        "scrgbClr" => {
            let ch = |k: &str| -> u8 {
                let v = c.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 100_000.0;
                (to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8
            };
            Some(Rgba::rgb(ch("r"), ch("g"), ch("b")))
        }
        "hslClr" => {
            let h = c
                .get("hue")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
                / 60_000.0;
            let s = c
                .get("sat")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
                / 100_000.0;
            let l = c
                .get("lum")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
                / 100_000.0;
            Some(from_hsl(h / 360.0, s, l, 1.0))
        }
        _ => None,
    }
}

fn preset(name: &str) -> Option<Rgba> {
    let v: u32 = match name {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "gray" | "grey" => 0x808080,
        "darkGray" | "dkGray" => 0xA9A9A9,
        "lightGray" | "ltGray" => 0xD3D3D3,
        "orange" => 0xFFA500,
        "purple" => 0x800080,
        "navy" => 0x000080,
        "silver" => 0xC0C0C0,
        "cyan" | "aqua" => 0x00FFFF,
        "magenta" | "fuchsia" => 0xFF00FF,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "teal" => 0x008080,
        "lime" => 0x00FF00,
        _ => return None,
    };
    Some(Rgba((v << 8) | 0xFF))
}

fn to_srgb(linear: f64) -> f64 {
    if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

fn to_linear(s: f64) -> f64 {
    if s <= 0.040_45 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// RGB (0..=1 each) to HSL (h in 0..1).
fn to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-12 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Rgba {
    let (r, g, b) = if s <= 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue = |mut t: f64| {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
    };
    rgba_f(r, g, b, a)
}

fn rgba_f(r: f64, g: f64, b: f64, a: f64) -> Rgba {
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    Rgba((c(r) << 24) | (c(g) << 16) | (c(b) << 8) | c(a))
}

/// Applies the transform children of colour element `c` to `base`, in document order.
pub(crate) fn transform(base: Rgba, c: &El) -> Rgba {
    let mut r = base.r() as f64 / 255.0;
    let mut g = base.g() as f64 / 255.0;
    let mut b = base.b() as f64 / 255.0;
    let mut a = base.a() as f64 / 255.0;
    for t in c.els() {
        let Some(v) = pct(t) else { continue };
        match t.local() {
            "alpha" => a = v,
            "alphaMod" => a *= v,
            "alphaOff" => a += v,
            "lumMod" | "lumOff" | "satMod" | "satOff" | "hueMod" | "hueOff" => {
                let (mut h, mut s, mut l) = to_hsl(r, g, b);
                match t.local() {
                    "lumMod" => l *= v,
                    "lumOff" => l += v,
                    "satMod" => s *= v,
                    "satOff" => s += v,
                    // hueOff is in 60000ths of a degree, not a percentage.
                    "hueOff" => h += v * 100_000.0 / 60_000.0 / 360.0,
                    _ => h *= v,
                }
                let h = h.rem_euclid(1.0);
                let c = from_hsl(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0), 1.0);
                (r, g, b) = (
                    c.r() as f64 / 255.0,
                    c.g() as f64 / 255.0,
                    c.b() as f64 / 255.0,
                );
            }
            // Tint and shade work on linear RGB, as PowerPoint does.
            "tint" => {
                let f = |x: f64| to_srgb(1.0 - (1.0 - to_linear(x)) * v);
                (r, g, b) = (f(r), f(g), f(b));
            }
            "shade" => {
                let f = |x: f64| to_srgb(to_linear(x) * v);
                (r, g, b) = (f(r), f(g), f(b));
            }
            _ => {}
        }
    }
    rgba_f(r, g, b, a.clamp(0.0, 1.0))
}
