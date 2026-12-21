//! `settings.xml`: the active sheet, frozen panes and grid lines of the first view.

use std::collections::HashMap;

use super::dom::Element;

#[derive(Default, PartialEq)]
pub(super) struct SheetView {
    /// Frozen (columns, rows).
    pub frozen: Option<(u32, u32)>,
    pub show_grid: Option<bool>,
}

#[derive(Default)]
pub(super) struct Settings {
    pub active: Option<String>,
    pub show_grid: Option<bool>,
    pub sheets: HashMap<String, SheetView>,
}

fn item(entry: &Element, name: &str) -> Option<String> {
    entry
        .elements()
        .find(|e| e.name == "config:config-item" && e.attr("config:name") == Some(name))
        .map(Element::text)
}

fn number(entry: &Element, name: &str) -> u32 {
    item(entry, name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

pub(super) fn read(root: &Element) -> Settings {
    let mut out = Settings::default();
    let view = root
        .child("office:settings")
        .into_iter()
        .flat_map(Element::elements)
        .find(|e| {
            e.name == "config:config-item-set" && e.attr("config:name") == Some("ooo:view-settings")
        })
        .and_then(|set| {
            set.elements().find(|e| {
                e.name == "config:config-item-map-indexed" && e.attr("config:name") == Some("Views")
            })
        })
        .and_then(|views| views.child("config:config-item-map-entry"));
    let Some(view) = view else { return out };
    out.active = item(view, "ActiveTable").filter(|n| !n.is_empty());
    out.show_grid = item(view, "ShowGrid").map(|v| v.trim() == "true");
    let tables = view.elements().find(|e| {
        e.name == "config:config-item-map-named" && e.attr("config:name") == Some("Tables")
    });
    for entry in tables.into_iter().flat_map(Element::elements) {
        let Some(name) = entry.attr("config:name") else {
            continue;
        };
        // Mode 2 is a fixed split (frozen); 1 is a movable one.
        let cols = if number(entry, "HorizontalSplitMode") == 2 {
            number(entry, "HorizontalSplitPosition")
        } else {
            0
        };
        let rows = if number(entry, "VerticalSplitMode") == 2 {
            number(entry, "VerticalSplitPosition")
        } else {
            0
        };
        out.sheets.insert(
            name.to_string(),
            SheetView {
                frozen: (cols > 0 || rows > 0).then_some((cols, rows)),
                show_grid: item(entry, "ShowGrid").map(|v| v.trim() == "true"),
            },
        );
    }
    out
}
