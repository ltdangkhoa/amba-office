//! `settings.xml`: frozen panes, and the view's sheet entries when sheets are renamed or
//! deleted. Every other setting stays as it was.

use super::super::xtree::{self, esc, XDoc, XEl, XNode};

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0""#;

/// A `settings.xml` with an empty first view, for a package that has none.
pub(super) fn empty() -> XDoc {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-settings {NS} office:version="1.3"><office:settings><config:config-item-set config:name="ooo:view-settings"><config:config-item-map-indexed config:name="Views"><config:config-item-map-entry><config:config-item-map-named config:name="Tables"/></config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>"#
    );
    xtree::parse(xml.into_bytes(), false).expect("settings template")
}

fn named<'a>(e: &'a mut XEl, tag: &str, name: &str) -> Option<&'a mut XEl> {
    e.elements_mut()
        .find(|c| c.name == tag && c.attr("config:name").as_deref() == Some(name))
}

/// The first view entry, created when missing.
fn view(doc: &mut XDoc) -> Option<&mut XEl> {
    let settings = doc.root.child_mut("office:settings")?;
    if named(settings, "config:config-item-set", "ooo:view-settings").is_none() {
        settings.push(XEl::new("config:config-item-set").with("config:name", "ooo:view-settings"));
    }
    let set = named(settings, "config:config-item-set", "ooo:view-settings")?;
    if named(set, "config:config-item-map-indexed", "Views").is_none() {
        set.push(XEl::new("config:config-item-map-indexed").with("config:name", "Views"));
    }
    let views = named(set, "config:config-item-map-indexed", "Views")?;
    if views.child("config:config-item-map-entry").is_none() {
        views.push(XEl::new("config:config-item-map-entry"));
    }
    views.child_mut("config:config-item-map-entry")
}

fn tables(view: &mut XEl) -> &mut XEl {
    if named(view, "config:config-item-map-named", "Tables").is_none() {
        view.push(XEl::new("config:config-item-map-named").with("config:name", "Tables"));
    }
    named(view, "config:config-item-map-named", "Tables").expect("tables entry")
}

/// Sets config item `name` of `entry` to `value`, adding it with `kind` when missing.
fn set_item(entry: &mut XEl, name: &str, kind: &str, value: &str) {
    match named(entry, "config:config-item", name) {
        Some(item) => item.children = vec![XNode::Text(esc(value))],
        None => {
            let mut item = XEl::new("config:config-item")
                .with("config:name", name)
                .with("config:type", kind);
            item.children.push(XNode::Text(esc(value)));
            // Items go before the maps of an entry.
            let at = entry
                .children
                .iter()
                .position(|c| matches!(c, XNode::El(e) if e.name != "config:config-item"))
                .unwrap_or(entry.children.len());
            entry.children.insert(at, XNode::El(item));
        }
    }
}

fn item_text(entry: &mut XEl, name: &str) -> Option<String> {
    named(entry, "config:config-item", name).map(|i| i.text())
}

/// Renames the sheet entry and the active sheet.
pub(super) fn rename(doc: &mut XDoc, from: &str, to: &str) {
    let Some(v) = view(doc) else { return };
    if item_text(v, "ActiveTable").as_deref() == Some(from) {
        set_item(v, "ActiveTable", "string", to);
    }
    if let Some(e) = named(tables(v), "config:config-item-map-entry", from) {
        e.set("config:name", to);
    }
}

/// Drops the sheet entry; the active sheet moves to `first` when it was the deleted one.
pub(super) fn delete(doc: &mut XDoc, name: &str, first: &str) {
    let Some(v) = view(doc) else { return };
    if item_text(v, "ActiveTable").as_deref() == Some(name) {
        set_item(v, "ActiveTable", "string", first);
    }
    tables(v)
        .children
        .retain(|c| !matches!(c, XNode::El(e) if e.attr("config:name").as_deref() == Some(name)));
}

/// Freezes the first `rows` rows and `cols` columns of `sheet` (both 0 unfreezes).
pub(super) fn freeze(doc: &mut XDoc, sheet: &str, cols: u32, rows: u32) {
    let Some(v) = view(doc) else { return };
    let t = tables(v);
    if named(t, "config:config-item-map-entry", sheet).is_none() {
        t.push(XEl::new("config:config-item-map-entry").with("config:name", sheet));
    }
    let e = named(t, "config:config-item-map-entry", sheet).expect("sheet entry");
    let mode = |n: u32| if n > 0 { "2" } else { "0" };
    set_item(e, "HorizontalSplitMode", "short", mode(cols));
    set_item(e, "VerticalSplitMode", "short", mode(rows));
    set_item(e, "HorizontalSplitPosition", "int", &cols.to_string());
    set_item(e, "VerticalSplitPosition", "int", &rows.to_string());
    set_item(
        e,
        "ActiveSplitRange",
        "short",
        match (cols > 0, rows > 0) {
            (true, true) => "3",
            (true, false) => "3",
            (false, true) => "2",
            (false, false) => "2",
        },
    );
    set_item(e, "PositionLeft", "int", "0");
    set_item(e, "PositionRight", "int", &cols.to_string());
    set_item(e, "PositionTop", "int", "0");
    set_item(e, "PositionBottom", "int", &rows.to_string());
}
