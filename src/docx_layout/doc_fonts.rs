//! The document's font table (`word/fontTable.xml`): a family the font library cannot resolve by
//! name is drawn with its alternative name, or with a face of the class the table gives it, so a
//! missing serif font stays serif and its lines break close to the original.

use std::collections::HashMap;
use std::ops::Deref;

use crate::verifier::xml::El;

use super::props::attr;
use crate::text::{table_class, FontLibrary};
use crate::xlsx::style_table::Theme;

/// The family to draw for each font of `table` the library has no face for by name (keys in
/// lower case): its `w:altName` when that resolves, else its class ([`table_class`]).
pub(crate) fn substitutes(table: Option<&El>, fonts: &FontLibrary) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for f in table.into_iter().flat_map(|t| t.els()) {
        let Some(name) = attr(f, "name").filter(|n| f.local() == "font" && !n.is_empty()) else {
            continue;
        };
        if fonts.resolves_by_name(name) {
            continue;
        }
        let val = |k: &str| f.child(k).and_then(|e| attr(e, "val"));
        let sub = val("altName")
            .filter(|a| fonts.resolves_by_name(a))
            .or_else(|| {
                let family = val("family").unwrap_or_default();
                table_class(family, val("pitch").unwrap_or_default(), val("panose1"))
            });
        if let Some(s) = sub {
            out.insert(name.to_lowercase(), s.to_string());
        }
    }
    out
}

/// The theme plus the document's font substitutes: what run properties resolve against.
#[derive(Debug, Clone)]
pub(crate) struct DocTheme {
    theme: Theme,
    subs: HashMap<String, String>,
}

impl DocTheme {
    /// `theme` with its major and minor fonts substituted too.
    pub(crate) fn new(mut theme: Theme, subs: HashMap<String, String>) -> DocTheme {
        let mut out = DocTheme {
            theme: Theme::office(),
            subs,
        };
        theme.major_font = out.font(&theme.major_font);
        theme.minor_font = out.font(&theme.minor_font);
        out.theme = theme;
        out
    }

    /// The family to draw for the requested one.
    pub(crate) fn font(&self, name: &str) -> String {
        if self.subs.is_empty() {
            return name.to_string();
        }
        self.subs
            .get(&name.to_lowercase())
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }
}

impl From<Theme> for DocTheme {
    fn from(theme: Theme) -> DocTheme {
        DocTheme::new(theme, HashMap::new())
    }
}

impl Deref for DocTheme {
    type Target = Theme;

    fn deref(&self) -> &Theme {
        &self.theme
    }
}
