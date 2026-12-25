//! Charts on slides: the chart part behind a graphic frame, parsed with the slide's theme and
//! colour map and drawn natively by [`crate::chart`].

use std::rc::Rc;

use crate::verifier::xml::El;

use super::package::Package;
use super::theme::Colors;
use crate::chart::{self, Chart, ChartTheme, DataSource};
use crate::color::Rgba;
use crate::numfmt::{FormatOptions, Locale, NumberLocale};
use crate::xlsx::view::BookCells;

/// A slide's theme and colour map as a chart theme.
pub(crate) struct SlideTheme<'a, 'c>(pub &'a Colors<'c>);

impl ChartTheme for SlideTheme<'_, '_> {
    fn scheme_color(&self, name: &str) -> Option<Rgba> {
        self.0.scheme(name)
    }

    fn font(&self, typeface: &str) -> String {
        self.0.theme.font(typeface)
    }
}

/// The root of the chart part a frame's `a:graphicData` points to (`c:chart r:id`).
pub(crate) fn chart_root(pkg: &mut Package, part: &str, data: Option<&El>) -> Option<Rc<El>> {
    chart_part(pkg, part, data).map(|(_, root)| root)
}

/// The chart part a frame points to: its path and root.
fn chart_part(pkg: &mut Package, part: &str, data: Option<&El>) -> Option<(String, Rc<El>)> {
    let rid = data?
        .els()
        .next()?
        .attrs
        .iter()
        .find(|(k, _)| k.ends_with(":id"))
        .map(|(_, v)| v.clone())?;
    let target = pkg.target(part, &rid)?;
    let root = pkg.root(&target)?;
    Some((target, root))
}

/// Number formatting of chart labels in the UI language, with the signs of the person.
pub(crate) fn format_options(language: &str, numbers: Option<NumberLocale>) -> FormatOptions {
    let l = Locale::from_tag(language);
    FormatOptions {
        date1904: false,
        locale: numbers.map_or(l, |n| l.with_numbers(n)),
    }
}

/// The chart a frame shows, when its part parses and its type is drawn natively.
pub(crate) fn native_chart(
    pkg: &mut Package,
    part: &str,
    data: Option<&El>,
    colors: &Colors<'_>,
    format: &FormatOptions,
) -> Option<Chart> {
    let uri = data?.get("uri")?;
    if !uri.ends_with("/chart") {
        return None;
    }
    let (target, root) = chart_part(pkg, part, data)?;
    let mut opts = *format;
    opts.date1904 = root
        .child("date1904")
        .is_some_and(|d| matches!(d.get("val"), Some("1" | "true")));
    // Series without cached points read the stored cells of the chart's embedded workbook
    // (`c:externalData r:id`), first sheet for references without a sheet name.
    let book = chart::needs_source(&root)
        .then(|| {
            let rid = root
                .child("externalData")?
                .attrs
                .iter()
                .find_map(|(k, v)| (k.ends_with(":id") || k == "id").then(|| v.clone()))?;
            pkg.workbook(&target, &rid)
        })
        .flatten();
    let cells = book
        .as_deref()
        .map(|wb| BookCells::new(wb, 0, opts.locale, false));
    let source = cells.as_ref().map(|c| c as &dyn DataSource);
    chart::parse(&root, &SlideTheme(colors), source, &opts).ok()
}

/// Whether an `mc:AlternateContent` choice holds a chart frame drawn natively, so it is
/// preferred over the fallback picture.
pub(crate) fn choice_has_native_chart(
    pkg: &mut Package,
    part: &str,
    choice: &El,
    colors: &Colors<'_>,
    format: &FormatOptions,
) -> bool {
    choice.els().any(|e| {
        e.local() == "graphicFrame"
            && native_chart(
                pkg,
                part,
                e.child("graphic").and_then(|g| g.child("graphicData")),
                colors,
                format,
            )
            .is_some()
    })
}
