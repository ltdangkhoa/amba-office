//! The owner's delete (X2P-F4) and move or resize (X2P-F4d) of one picture, shape, group or
//! chart on a worksheet. A delete removes the anchor from the sheet's drawing part; the media
//! or chart part it used stays in the package, unreferenced by the drawing (Excel opens such
//! files). A move rewrites the anchor's corners in place, keeping its kind and `editAs`.
//! Undo is the revision snapshot.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::recalc::RecalcStats;
use super::scope::{EditScope, Obj};
use super::{EResult, Workbook};
use crate::edit::Edited;

const ANCHORS: [&str; 3] = ["twoCellAnchor", "oneCellAnchor", "absoluteAnchor"];

/// EMUs per CSS pixel (96 dpi).
pub const EMU_PER_PX: f64 = 9525.0;

/// A cell corner plus an offset into the cell, CSS pixels (as `SheetChart` reports them).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Corner {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Offset right of the column's left edge, px.
    pub dx: f64,
    /// Offset below the row's top edge, px.
    pub dy: f64,
}

/// Where a moved or resized object goes: its corners on the grid and the same box in sheet
/// pixels from A1's top-left corner (for absolute anchors and the object's own transform).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Placement {
    /// Top-left corner.
    pub from: Corner,
    /// Bottom-right corner.
    pub to: Corner,
    /// Left edge, px from column A.
    pub x: f64,
    /// Top edge, px from row 1.
    pub y: f64,
    /// Width, px.
    pub width: f64,
    /// Height, px.
    pub height: f64,
}

impl Placement {
    /// Whether the box is usable: finite and at least one pixel each way.
    pub fn valid(&self) -> bool {
        let all = [
            self.x,
            self.y,
            self.width,
            self.height,
            self.from.dx,
            self.from.dy,
            self.to.dx,
            self.to.dy,
        ];
        all.iter().all(|v| v.is_finite()) && self.width >= 1.0 && self.height >= 1.0
    }
}

fn emu(px: f64) -> String {
    ((px.max(0.0) * EMU_PER_PX).round() as i64).to_string()
}

/// Rewrites a `from`/`to` marker to `c` (col, colOff, row, rowOff keep their order).
fn set_marker(m: &mut El, c: &Corner) {
    for e in m.els_mut() {
        match e.local() {
            "col" => e.set_text(&c.col.to_string()),
            "row" => e.set_text(&c.row.to_string()),
            "colOff" => e.set_text(&emu(c.dx)),
            "rowOff" => e.set_text(&emu(c.dy)),
            _ => {}
        }
    }
}

fn set_pair(e: Option<&mut El>, x: &str, y: &str, vx: f64, vy: f64) {
    if let Some(e) = e {
        e.set(x, &emu(vx));
        e.set(y, &emu(vy));
    }
}

/// Moves the object's own transform (`off`/`ext` of its top-level xfrm) onto `p`; a group's
/// child offsets stay, so its children follow the group.
fn set_xfrm(object: &mut El, p: &Placement) {
    let holder = match object.local() {
        "graphicFrame" => Some(object),
        "sp" | "pic" | "cxnSp" => object.child_mut("spPr"),
        "grpSp" => object.child_mut("grpSpPr"),
        _ => None,
    };
    let Some(xfrm) = holder.and_then(|h| h.child_mut("xfrm")) else {
        return;
    };
    set_pair(xfrm.child_mut("off"), "x", "y", p.x, p.y);
    set_pair(xfrm.child_mut("ext"), "cx", "cy", p.width, p.height);
}

/// The index among `root`'s children of its `anchor`-th element, if that is an anchor.
pub(super) fn anchor_at(root: &El, sheet: &str, anchor: u32) -> EResult<usize> {
    let at = root
        .children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(_)))
        .nth(anchor as usize)
        .map(|(i, _)| i)
        .ok_or_else(|| format!("no drawing object {anchor} on sheet '{sheet}'"))?;
    match &root.children[at] {
        Node::El(e) if ANCHORS.contains(&e.local()) => Ok(at),
        _ => Err(format!(
            "drawing object {anchor} on sheet '{sheet}' is not anchored"
        )),
    }
}

/// The path of `sheet`'s drawing part.
pub(super) fn drawing_part(wb: &mut Workbook, sheet: &str) -> EResult<String> {
    let part = wb.sheet_part(sheet)?;
    wb.rels_of(&part)?
        .into_iter()
        .find(|r| r.kind == "drawing" && !r.external)
        .map(|r| r.target)
        .ok_or_else(|| format!("sheet '{sheet}' has no drawing"))
}

/// Each anchor of `sheet`'s drawing as its position and object kind (XML text of its
/// markers, ids left out), in order, none when it has no drawing; the `.xls` drawing edit
/// compares them before and after.
#[cfg_attr(not(feature = "legacy"), allow(dead_code))]
pub(crate) fn anchors_of(input: &[u8], sheet: &str) -> EResult<Vec<String>> {
    let mut wb = Workbook::open(input.to_vec())?;
    let Ok(drawing) = drawing_part(&mut wb, sheet) else {
        return Ok(Vec::new());
    };
    let doc = wb.doc(&drawing)?;
    Ok(doc
        .root
        .els()
        .filter(|e| ANCHORS.contains(&e.local()))
        .map(|e| {
            let mut s = String::new();
            for c in e.els() {
                match c.local() {
                    "from" | "to" | "pos" | "ext" => crate::verifier::xml::write_el(c, &mut s),
                    "clientData" => {}
                    kind => s.push_str(kind),
                }
            }
            s
        })
        .collect())
}

fn edited(wb: Workbook, sheet: &str, applied: String) -> EResult<Edited> {
    let mut scope = EditScope::default();
    scope.object(sheet, Obj::Charts);
    Ok(Edited {
        bytes: wb.save()?,
        scope,
        applied: vec![applied],
        recalc: RecalcStats::default(),
    })
}

/// Moves or resizes the `anchor`-th object of `sheet`'s drawing part to `p`: a two-cell
/// anchor takes both corners, a one-cell anchor the top-left corner and the size, an
/// absolute anchor the position and the size. A group moves as one.
pub fn move_drawing(input: &[u8], sheet: &str, anchor: u32, p: &Placement) -> EResult<Edited> {
    if !p.valid() {
        return Err(format!(
            "drawing object {anchor}: a {} x {} px box cannot be placed",
            p.width, p.height
        ));
    }
    let mut wb = Workbook::open(input.to_vec())?;
    let drawing = drawing_part(&mut wb, sheet)?;
    let doc = wb.doc(&drawing)?;
    let at = anchor_at(&doc.root, sheet, anchor)?;
    let Node::El(a) = &mut doc.root.children[at] else {
        unreachable!("anchor_at returns an element")
    };
    let kind = a.local().to_string();
    if kind == "absoluteAnchor" {
        set_pair(a.child_mut("pos"), "x", "y", p.x, p.y);
    } else if let Some(m) = a.child_mut("from") {
        set_marker(m, &p.from);
    }
    if kind == "twoCellAnchor" {
        if let Some(m) = a.child_mut("to") {
            set_marker(m, &p.to);
        }
    } else {
        set_pair(a.child_mut("ext"), "cx", "cy", p.width, p.height);
    }
    if let Some(object) = a
        .els_mut()
        .find(|e| matches!(e.local(), "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame"))
    {
        set_xfrm(object, p);
    }
    wb.touch(&drawing);
    edited(
        wb,
        sheet,
        format!("moved drawing object {anchor} on '{sheet}'"),
    )
}

/// Removes the `anchor`-th child element of `sheet`'s drawing part (the index
/// `SheetChart::anchor` reports).
pub fn delete_drawing(input: &[u8], sheet: &str, anchor: u32) -> EResult<Edited> {
    let mut wb = Workbook::open(input.to_vec())?;
    let drawing = drawing_part(&mut wb, sheet)?;
    let doc = wb.doc(&drawing)?;
    let at = anchor_at(&doc.root, sheet, anchor)?;
    doc.root.children.remove(at);
    wb.touch(&drawing);
    edited(
        wb,
        sheet,
        format!("deleted drawing object {anchor} on '{sheet}'"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsx::test_support::part_text;

    #[test]
    fn deletes_one_anchor_and_refuses_a_missing_one() {
        let book = crate::xlsx::view::tests_drawings::drawings_book();
        let before = part_text(&book, "xl/drawings/drawing1.xml");
        assert!(before.contains("<xdr:pic>") || before.contains(":pic>"));
        let out = delete_drawing(&book, "Sheet1", 0).unwrap();
        let after = part_text(&out.bytes, "xl/drawings/drawing1.xml");
        assert!(
            !after.contains("pic>") && after.contains("Ghi chú"),
            "{after}"
        );
        assert!(out
            .scope
            .objects
            .contains(&("Sheet1".to_string(), Obj::Charts)));
        assert!(delete_drawing(&book, "Sheet1", 5).is_err());
        assert!(delete_drawing(&book, "Nope", 0).is_err());
    }

    fn with_drawing(edit: impl Fn(&str) -> String) -> Vec<u8> {
        let book = crate::xlsx::view::tests_drawings::drawings_book();
        let mut wb = Workbook::open(book).unwrap();
        let part = "xl/drawings/drawing1.xml";
        let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
        wb.put_raw(part, edit(&text).into_bytes());
        wb.save().unwrap()
    }

    fn place(c0: u32, r0: u32, c1: u32, r1: u32) -> Placement {
        Placement {
            from: Corner {
                row: r0,
                col: c0,
                dx: 4.0,
                dy: 2.0,
            },
            to: Corner {
                row: r1,
                col: c1,
                dx: 0.0,
                dy: 0.0,
            },
            x: c0 as f64 * 64.0 + 4.0,
            y: r0 as f64 * 20.0 + 2.0,
            width: 128.0,
            height: 80.0,
        }
    }

    fn marker(xml: &str, tag: &str, anchor: usize) -> String {
        let a = xml.split("Anchor").nth(1 + anchor * 2).unwrap_or("");
        let from = a.split(&format!("<xdr:{tag}>")).nth(1).unwrap_or("");
        from.split(&format!("</xdr:{tag}>"))
            .next()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn moves_both_corners_of_a_two_cell_anchor_and_its_transform() {
        let book = crate::xlsx::view::tests_drawings::drawings_book();
        let out = move_drawing(&book, "Sheet1", 1, &place(3, 9, 5, 13)).unwrap();
        let xml = part_text(&out.bytes, "xl/drawings/drawing1.xml");
        let from = marker(&xml, "from", 1);
        assert!(
            from.contains("<xdr:col>3</xdr:col>")
                && from.contains("<xdr:colOff>38100</xdr:colOff>"),
            "{from}"
        );
        assert!(
            from.contains("<xdr:row>9</xdr:row>")
                && from.contains("<xdr:rowOff>19050</xdr:rowOff>"),
            "{from}"
        );
        let to = marker(&xml, "to", 1);
        assert!(
            to.contains("<xdr:col>5</xdr:col>") && to.contains("<xdr:row>13</xdr:row>"),
            "{to}"
        );
        // The text box's own transform follows; the picture (anchor 0) stays.
        assert!(
            xml.contains(r#"<a:ext cx="1219200" cy="762000"/>"#),
            "{xml}"
        );
        assert_eq!(
            marker(&xml, "from", 0),
            marker(&part_text(&book, "xl/drawings/drawing1.xml"), "from", 0)
        );
        assert!(out
            .scope
            .objects
            .contains(&("Sheet1".to_string(), Obj::Charts)));
    }

    #[test]
    fn a_one_cell_anchor_takes_the_corner_and_the_size() {
        let book = with_drawing(|xml| {
            let first = xml.find("<xdr:twoCellAnchor").unwrap();
            let end = xml[first..].find("</xdr:to>").unwrap() + first + "</xdr:to>".len();
            let start_to = xml[first..].find("<xdr:to>").unwrap() + first;
            let head = xml[first..start_to].replace("twoCellAnchor", "oneCellAnchor");
            let tail = xml[end..].replacen("</xdr:twoCellAnchor>", "</xdr:oneCellAnchor>", 1);
            format!("{}{head}<xdr:ext cx=\"1\" cy=\"1\"/>{tail}", &xml[..first])
        });
        let out = move_drawing(&book, "Sheet1", 0, &place(2, 4, 4, 8)).unwrap();
        let xml = part_text(&out.bytes, "xl/drawings/drawing1.xml");
        assert!(xml.contains("<xdr:oneCellAnchor"), "{xml}");
        assert!(
            xml.contains(r#"<xdr:ext cx="1219200" cy="762000"/>"#),
            "{xml}"
        );
        assert!(
            marker(&xml, "from", 0).contains("<xdr:col>2</xdr:col>"),
            "{xml}"
        );
    }

    #[test]
    fn refuses_a_box_of_no_size_or_a_missing_object() {
        let book = crate::xlsx::view::tests_drawings::drawings_book();
        let mut p = place(1, 1, 2, 2);
        p.width = 0.0;
        assert!(move_drawing(&book, "Sheet1", 0, &p).is_err());
        p.width = f64::NAN;
        assert!(move_drawing(&book, "Sheet1", 0, &p).is_err());
        assert!(move_drawing(&book, "Sheet1", 7, &place(1, 1, 2, 2)).is_err());
    }
}
