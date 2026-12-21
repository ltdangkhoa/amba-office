//! Structural steps replayed on `content.xml` and `settings.xml`: rows and columns inserted
//! or deleted, sheets added, renamed, deleted and moved, and every reference moved with
//! them (or turned into `#REF!`), as the xlsx path does.

use super::super::xtree::{contains, XEl, XNode};
use super::grid::{self, ROWS};
use super::of;
use super::settings_out;
use super::{fail, Book, SaveError, SaveReport};
use crate::verifier::refs::{Axis, RefEdit};
use crate::xlsx::scope::{EditScope, Step};

/// Attributes holding ODF cell range addresses.
const ADDRESS_ATTRS: [&str; 9] = [
    "table:cell-range-address",
    "table:base-cell-address",
    "table:target-range-address",
    "table:print-ranges",
    "table:end-cell-address",
    "table:cell-address",
    "calcext:target-range-address",
    "calcext:base-cell-address",
    "table:source-cell-range-addresses",
];

/// Attributes holding formulas with bracketed references.
const FORMULA_ATTRS: [&str; 4] = [
    "table:formula",
    "table:expression",
    "table:condition",
    "calcext:value",
];

/// Parts of `content.xml` without references.
const NO_REFS: [&str; 3] = [
    "office:automatic-styles",
    "office:font-face-decls",
    "office:scripts",
];

/// Replays the batch's steps; returns whether `settings.xml` changed.
pub(super) fn replay(
    book: &mut Book,
    scope: &EditScope,
    report: &mut SaveReport,
) -> Result<bool, SaveError> {
    let mut settings = false;
    for step in &scope.steps {
        report.structure_steps += 1;
        match step {
            Step::AddSheet(name) => add_sheet(book, name)?,
            Step::Edit(e) => match e {
                RefEdit::Insert { sheet, axis, at, n } => {
                    let (t, src) = book.table(sheet)?;
                    match axis {
                        Axis::Row => grid::insert_rows(t, src, *at, *n)?,
                        Axis::Col => grid::insert_cols(t, src, *at, *n)?,
                    }
                    shift_all(book, e)?;
                }
                RefEdit::Delete { sheet, axis, at, n } => {
                    let (t, src) = book.table(sheet)?;
                    match axis {
                        Axis::Row => grid::delete_rows(t, src, *at, *n)?,
                        Axis::Col => grid::delete_cols(t, src, *at, *n)?,
                    }
                    shift_all(book, e)?;
                }
                RefEdit::Rename { from, to } => {
                    let (t, _) = book.table(from)?;
                    t.set("table:name", to);
                    shift_all(book, e)?;
                    if let Some(s) = book.settings.as_mut() {
                        settings_out::rename(s, from, to);
                        settings = true;
                    }
                }
                RefEdit::DeleteSheet { name } => {
                    let sp = Book::spreadsheet(&mut book.content.root)?;
                    sp.children.retain(|c| {
                        !matches!(c, XNode::El(e) if e.name == "table:table" && e.attr("table:name").as_deref() == Some(name.as_str()))
                    });
                    shift_all(book, e)?;
                    let first = book.table_names().into_iter().next().unwrap_or_default();
                    if let Some(s) = book.settings.as_mut() {
                        settings_out::delete(s, name, &first);
                        settings = true;
                    }
                }
                other => {
                    return Err(fail(
                        "ods_structure_unsupported",
                        format!("{other:?} is not replayed on .ods yet"),
                    ))
                }
            },
        }
    }
    Ok(settings)
}

/// Appends an empty sheet.
fn add_sheet(book: &mut Book, name: &str) -> Result<(), SaveError> {
    let sp = Book::spreadsheet(&mut book.content.root)?;
    let at = sp
        .children
        .iter()
        .rposition(|c| matches!(c, XNode::El(e) if e.name == "table:table"))
        .map_or(sp.children.len(), |i| i + 1);
    let mut t = XEl::new("table:table").with("table:name", name);
    t.push(XEl::new(grid::COL));
    t.push(grid::blank_row(1));
    sp.children.insert(at, XNode::El(t));
    Ok(())
}

/// Puts the tables in the twin's order.
pub(super) fn order(book: &mut Book, names: &[String]) -> Result<(), SaveError> {
    let sp = Book::spreadsheet(&mut book.content.root)?;
    let slots: Vec<usize> = sp
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, XNode::El(e) if e.name == "table:table"))
        .map(|(i, _)| i)
        .collect();
    let mut tables: Vec<XNode> = slots
        .iter()
        .map(|&i| std::mem::replace(&mut sp.children[i], XNode::Text(String::new())))
        .collect();
    let name_of = |n: &XNode| match n {
        XNode::El(e) => e.attr("table:name").unwrap_or_default(),
        _ => String::new(),
    };
    tables.sort_by_key(|t| {
        let n = name_of(t);
        names.iter().position(|x| *x == n).unwrap_or(usize::MAX)
    });
    for (slot, t) in slots.into_iter().zip(tables) {
        sp.children[slot] = t;
    }
    Ok(())
}

/// Moves every reference of the document with `edit`.
fn shift_all(book: &mut Book, edit: &RefEdit) -> Result<(), SaveError> {
    let names = book.table_names();
    for name in &names {
        let (t, src) = book.table(name)?;
        grid::map_slots(t, ROWS, &mut |_, node| {
            if let XNode::Row(r) = &node {
                let raw = &src[r.span.clone()];
                if !contains(raw, b"table:formula")
                    && !contains(raw, b"-address")
                    && !contains(raw, b"notify-on-update")
                {
                    return Ok(vec![node]);
                }
            }
            let keep = node.clone();
            let mut el = grid::materialize(src, node)?;
            let mut changed = false;
            shift_element(&mut el, edit, Some(name), false, &mut changed)?;
            Ok(vec![if changed { XNode::El(el) } else { keep }])
        })?;
    }
    // Everything outside the rows: names, validations, conditional formats, database
    // ranges, print ranges, shapes.
    let root = &mut book.content.root;
    let mut changed = false;
    for c in root.elements_mut() {
        if !NO_REFS.contains(&c.name.as_str()) {
            shift_element(c, edit, None, true, &mut changed)?;
        }
    }
    Ok(())
}

/// The element and its descendants (not unparsed rows) with their references moved.
/// `home` is the sheet unqualified references are on.
/// `skip_rows` leaves parsed rows alone (their pass already moved them).
fn shift_element(
    e: &mut XEl,
    edit: &RefEdit,
    home: Option<&str>,
    skip_rows: bool,
    changed: &mut bool,
) -> Result<(), SaveError> {
    let table_home = (e.name == "table:table")
        .then(|| e.attr("table:name"))
        .flatten();
    let home_owned = table_home.or(home.map(str::to_string));
    let home = home_owned.as_deref();
    let why = |r: String| {
        fail(
            "ods_structure_unsupported",
            format!("a reference cannot be moved: {r}"),
        )
    };
    for i in 0..e.attrs.len() {
        let (k, _) = &e.attrs[i];
        let k = k.clone();
        if ADDRESS_ATTRS.contains(&k.as_str()) {
            let v = e.attr(&k).unwrap_or_default();
            let moved = of::shift_addresses(&v, edit, home).map_err(why)?;
            if moved != v {
                *changed = true;
                if moved.is_empty() {
                    // Deleted whole: a named range becomes `#REF!`, a print range or a
                    // conditional format goes; anything else keeps its anchor.
                    match (e.name.as_str(), k.as_str()) {
                        ("table:named-range", "table:cell-range-address") => {
                            e.name = "table:named-expression".into();
                            e.remove("table:cell-range-address");
                            e.remove("table:range-usable-as");
                            e.set("table:expression", "of:=#REF!");
                            return Ok(());
                        }
                        ("calcext:conditional-format", _) => {
                            e.name = "amba:removed".into();
                            return Ok(());
                        }
                        (_, "table:print-ranges") => {
                            e.remove(&k);
                            return Ok(());
                        }
                        _ => {}
                    }
                } else {
                    let raw = super::super::xtree::esc(&moved);
                    e.attrs[i].1 = raw;
                }
            }
        } else if k == super::charts::NOTIFY_ATTR {
            // The ranges a chart shows: a range deleted whole becomes `#REF!`.
            let v = e.attr(&k).unwrap_or_default();
            let moved = super::charts::shift_list(&v, edit).map_err(why)?;
            if moved != v {
                *changed = true;
                e.attrs[i].1 = super::super::xtree::esc(&moved);
            }
        } else if FORMULA_ATTRS.contains(&k.as_str()) {
            let v = e.attr(&k).unwrap_or_default();
            if !v.contains('[') {
                continue;
            }
            let moved = of::shift(&v, edit, home).map_err(why)?;
            if moved != v {
                *changed = true;
                e.attrs[i].1 = super::super::xtree::esc(&moved);
            }
        }
    }
    for c in e.elements_mut() {
        if skip_rows && c.name == grid::ROW {
            continue;
        }
        shift_element(c, edit, home, skip_rows, changed)?;
    }
    e.children
        .retain(|c| !matches!(c, XNode::El(x) if x.name == "amba:removed"));
    Ok(())
}
