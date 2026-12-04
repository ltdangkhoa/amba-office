//! Moves, resizes and rotates one shape: writes its `a:xfrm` (`a:off`, `a:ext`, `rot`) and
//! nothing else. Works on `p:sp`, `p:pic`, `p:cxnSp` (frame in `p:spPr`), `p:graphicFrame`
//! (its own `p:xfrm`) and `p:grpSp` (`p:grpSpPr`; the child frame of the group is kept, so the
//! group scales its content as PowerPoint does).

use crate::verifier::xml::{El, Node};

use super::EResult;

/// Frame of a shape in EMU: x, y, cx, cy.
pub type Frame = (i64, i64, i64, i64);

/// One full turn in 60000ths of a degree.
const TURN: i64 = 21_600_000;
/// Largest offset or extent accepted (far past any slide).
pub const MAX_EMU: i64 = 10_000_000_000;

/// Whether `set_xfrm` can place this element.
pub fn can_place(e: &El) -> bool {
    matches!(e.local(), "sp" | "pic" | "cxnSp" | "graphicFrame" | "grpSp")
}

fn xfrm_of(e: &El) -> Option<&El> {
    match e.local() {
        "graphicFrame" => e.child("xfrm"),
        "grpSp" => e.child("grpSpPr")?.child("xfrm"),
        _ => e.child("spPr")?.child("xfrm"),
    }
}

/// The shape's own frame and rotation (60000ths of a degree), if it has an `a:xfrm` with
/// `a:off` and `a:ext`.
pub fn own_frame(e: &El) -> Option<(Frame, i64)> {
    let x = xfrm_of(e)?;
    let n = |e: &El, k: &str| e.get(k).and_then(|v| v.parse::<i64>().ok());
    let (off, ext) = (x.child("off")?, x.child("ext")?);
    let rot = n(x, "rot").unwrap_or(0);
    Some((
        (n(off, "x")?, n(off, "y")?, n(ext, "cx")?, n(ext, "cy")?),
        rot,
    ))
}

/// The container (`p:spPr` / `p:grpSpPr`) or, for a graphic frame, the shape itself.
fn holder(e: &mut El) -> EResult<&mut El> {
    if e.local() == "graphicFrame" {
        return Ok(e);
    }
    let name = if e.local() == "grpSp" {
        "grpSpPr"
    } else {
        "spPr"
    };
    if e.child(name).is_none() {
        let at = e
            .children
            .iter()
            .position(|n| matches!(n, Node::El(c) if c.local() == "blipFill"))
            .map_or(1, |i| i + 1);
        let at = at.min(e.children.len());
        e.children
            .insert(at, Node::El(El::new(&format!("p:{name}"))));
    }
    e.child_mut(name)
        .ok_or_else(|| "shape has no properties".into())
}

fn put(xf: &mut El, tag: &str, a: (&str, i64), b: (&str, i64)) {
    if xf.child(tag).is_none() {
        let at = match tag {
            "off" => 0,
            "ext" => usize::from(xf.child("off").is_some()),
            _ => xf.children.len(),
        };
        let at = at.min(xf.children.len());
        xf.children
            .insert(at, Node::El(El::new(&format!("a:{tag}"))));
    }
    let c = xf.child_mut(tag).expect("child");
    c.set(a.0, &a.1.to_string());
    c.set(b.0, &b.1.to_string());
}

/// Writes `frame` and, when given, `rot` (60000ths of a degree; reduced to one turn, `0`
/// removes the attribute) into the shape's `a:xfrm`, creating it when the shape inherits its
/// frame. Flips and every other attribute and child stay as they are.
pub fn set_xfrm(e: &mut El, frame: Frame, rot: Option<i64>) -> EResult<()> {
    if !can_place(e) {
        return Err(format!("a {} cannot be moved or resized", e.local()));
    }
    let (x, y, cx, cy) = frame;
    if cx < 0 || cy < 0 || [x, y, cx, cy].iter().any(|v| v.abs() > MAX_EMU) {
        return Err("the frame is out of range (size cannot be negative)".into());
    }
    let group = e.local() == "grpSp";
    let frame_tag = if e.local() == "graphicFrame" {
        "p:xfrm"
    } else {
        "a:xfrm"
    };
    let h = holder(e)?;
    if h.child("xfrm").is_none() {
        let at = if h.local() == "graphicFrame" { 1 } else { 0 };
        let at = at.min(h.children.len());
        h.children.insert(at, Node::El(El::new(frame_tag)));
    }
    let xf = h.child_mut("xfrm").expect("xfrm");
    if let Some(r) = rot {
        match r.rem_euclid(TURN) {
            0 => xf.remove("rot"),
            r => xf.set("rot", &r.to_string()),
        }
    }
    put(xf, "off", ("x", x), ("y", y));
    put(xf, "ext", ("cx", cx), ("cy", cy));
    if group && (xf.child("chOff").is_none() || xf.child("chExt").is_none()) {
        // A new group frame maps the children one to one.
        put(xf, "chOff", ("x", x), ("y", y));
        put(xf, "chExt", ("cx", cx), ("cy", cy));
    }
    Ok(())
}
