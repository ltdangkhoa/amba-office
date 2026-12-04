//! Theme colours and fonts (`xl/theme/theme1.xml`).

use crate::verifier::xml::{parse, El};
use serde::{Deserialize, Serialize};

use crate::color::Rgba;

/// The parts of a DrawingML theme that cell styles refer to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    /// In SpreadsheetML `theme="n"` order: lt1, dk1, lt2, dk2, accent1–6, hlink, folHlink.
    pub colors: [Rgba; 12],
    /// Latin typeface of the major (headings) font.
    pub major_font: String,
    /// Latin typeface of the minor (body) font.
    pub minor_font: String,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::office()
    }
}

impl Theme {
    /// The default theme of Office 2013 and later.
    pub fn office() -> Theme {
        let hex = [
            0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000,
            0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72,
        ];
        Theme {
            colors: hex.map(|h: u32| Rgba((h << 8) | 0xFF)),
            major_font: "Calibri Light".into(),
            minor_font: "Calibri".into(),
        }
    }

    /// Parses a theme part. Missing pieces keep the Office defaults.
    pub fn parse(xml: &[u8]) -> Result<Theme, String> {
        let doc = parse(xml)?;
        let mut t = Theme::office();
        let elements = doc.root.child("themeElements");
        if let Some(scheme) = elements.and_then(|e| e.child("clrScheme")) {
            const SLOTS: [&str; 12] = [
                "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
                "accent6", "hlink", "folHlink",
            ];
            for (i, name) in SLOTS.iter().enumerate() {
                if let Some(c) = scheme.child(name).and_then(scheme_color) {
                    t.colors[i] = c;
                }
            }
        }
        if let Some(fonts) = elements.and_then(|e| e.child("fontScheme")) {
            let face = |which: &str| {
                fonts
                    .child(which)
                    .and_then(|f| f.child("latin"))
                    .and_then(|l| l.get("typeface"))
                    .map(String::from)
            };
            if let Some(f) = face("majorFont").filter(|f| !f.is_empty()) {
                t.major_font = f;
            }
            if let Some(f) = face("minorFont").filter(|f| !f.is_empty()) {
                t.minor_font = f;
            }
        }
        Ok(t)
    }

    /// Theme colour `index` (as in `<color theme="n"/>`).
    pub fn color(&self, index: u32) -> Option<Rgba> {
        self.colors.get(index as usize).copied()
    }
}

fn scheme_color(slot: &El) -> Option<Rgba> {
    let c = slot.els().next()?;
    match c.local() {
        "srgbClr" => Rgba::from_hex(c.get("val")?),
        "sysClr" => c
            .get("lastClr")
            .and_then(Rgba::from_hex)
            .or_else(|| match c.get("val") {
                Some("window") => Some(Rgba::WHITE),
                Some(_) => Some(Rgba::BLACK),
                None => None,
            }),
        _ => None,
    }
}

/// The theme part named in `xl/_rels/workbook.xml.rels`.
pub(crate) fn theme_target(rels: &[u8]) -> Option<String> {
    let doc = parse(rels).ok()?;
    let rel = doc
        .root
        .els()
        .find(|r| r.get("Type").is_some_and(|t| t.ends_with("/theme")))?;
    let target = rel.get("Target")?;
    Some(match target.strip_prefix('/') {
        Some(abs) => abs.to_string(),
        None => format!("xl/{target}"),
    })
}
