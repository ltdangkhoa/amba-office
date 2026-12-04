//! Tables in a `.doc` save (BIN14): a cell's paragraphs carry `sprmPFInTable` and
//! `sprmPItap`, the last one ends with a cell mark (0x07), and each row closes with a row-end
//! mark whose PAPX holds the row (`sprmPFTtp`) and its table properties (TAPX):
//! `sprmTDefTable` (cell boundaries and `TC80`s), the cell gap, the table borders, the cell
//! shading, the alignment and the row height.
//!
//! A row whose properties did not change keeps its row-end PAPX byte for byte (existing merges
//! included); other rows are encoded from the docx `w:tblPr`, `w:trPr` and `w:tcPr`. New
//! merges are refused (`doc_table_merge_unsupported`), and so are properties the encoder does
//! not know (`doc_table_unsupported`).

use super::encode::{sgc, spans};
use super::twin;
use super::SaveError;
use crate::ods::dom::Element;

/// The cell gap Word uses when a table gives none (half of 0.15").
const GAP: i32 = 108;
/// Most cells a row may have (`itcMac`).
const MAX_CELLS: usize = 63;

const IN_TABLE: u16 = 0x2416;
const TTP: u16 = 0x2417;
const ITAP: u16 = 0x6649;
/// Paragraph sprms that place a paragraph in a table.
const PLACE: [u16; 6] = [IN_TABLE, TTP, ITAP, 0x244B, 0x244C, 0x664A];

fn unsupported(what: impl Into<String>) -> SaveError {
    SaveError::new(
        "doc_table_unsupported",
        format!(
            "{} cannot be saved into a .doc yet; save a .docx copy",
            what.into()
        ),
    )
}

fn merge() -> SaveError {
    SaveError::new(
        "doc_table_merge_unsupported",
        "new merged cells cannot be saved into a .doc yet; save a .docx copy",
    )
}

/// `grpprl` placed in a table cell (`in_cell`) or outside any table. A `grpprl` already in
/// that place is returned unchanged.
pub(super) fn place(g: &[u8], in_cell: bool) -> Vec<u8> {
    let ops: Vec<(u16, std::ops::Range<usize>)> = spans(g);
    let flag = |op: u16| {
        ops.iter()
            .find(|(o, _)| *o == op)
            .is_some_and(|(_, r)| g.get(r.start + 2) == Some(&1))
    };
    let tabular = ops.iter().any(|(o, _)| PLACE.contains(o) || sgc(*o) == 5);
    let clean_cell = flag(IN_TABLE)
        && !flag(TTP)
        && ops
            .iter()
            .all(|(o, _)| sgc(*o) != 5 && ![0x244B, 0x244C, 0x664A].contains(o));
    if (in_cell && clean_cell) || (!in_cell && !tabular) {
        return g.to_vec();
    }
    let mut out = Vec::with_capacity(g.len() + 9);
    for (op, r) in &ops {
        if !PLACE.contains(op) && sgc(*op) != 5 {
            out.extend_from_slice(&g[r.clone()]);
        }
    }
    if in_cell {
        out.extend_from_slice(&cell_sprms());
    }
    out
}

/// `sprmPFInTable` and `sprmPItap` 1.
fn cell_sprms() -> Vec<u8> {
    let mut v = Vec::with_capacity(9);
    v.extend_from_slice(&IN_TABLE.to_le_bytes());
    v.push(1);
    v.extend_from_slice(&ITAP.to_le_bytes());
    v.extend_from_slice(&1i32.to_le_bytes());
    v
}

fn put(out: &mut Vec<u8>, op: u16, arg: &[u8]) {
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(arg);
}

/// A variable-length sprm: the size byte (or word, for `sprmTDefTable`) then the operand.
fn put_var(out: &mut Vec<u8>, op: u16, arg: &[u8]) {
    out.extend_from_slice(&op.to_le_bytes());
    if op == 0xD608 {
        out.extend_from_slice(&((arg.len() + 1) as u16).to_le_bytes());
    } else {
        out.push(arg.len() as u8);
    }
    out.extend_from_slice(arg);
}

fn attr_i32(e: &Element, name: &str) -> Option<i32> {
    e.attr(name).and_then(|v| v.parse().ok())
}

/// A width element (`w:tblInd`, `w:tcW`, a cell margin) in twips, when it is in twips.
fn dxa(e: Option<&Element>) -> Option<i32> {
    let e = e?;
    match e.attr("w:type") {
        None | Some("dxa") => attr_i32(e, "w:w"),
        _ => None,
    }
}

fn color(v: Option<&str>) -> Result<[u8; 4], SaveError> {
    match v {
        None | Some("auto") => Ok([0, 0, 0, 0xFF]),
        Some(h) if h.len() == 6 => {
            let n = u32::from_str_radix(h, 16).map_err(|_| unsupported("this colour"))?;
            Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8, 0])
        }
        _ => Err(unsupported("this colour")),
    }
}

fn brc_kind(v: &str) -> Result<u8, SaveError> {
    Ok(match v {
        "nil" | "none" => 0,
        "single" => 1,
        "thick" => 2,
        "double" => 3,
        "dotted" => 6,
        "dashed" => 7,
        "dotDash" => 8,
        "dotDotDash" => 9,
        "triple" => 10,
        "dashSmallGap" => 22,
        other => return Err(unsupported(format!("a '{other}' border"))),
    })
}

/// A `Brc` (8 bytes) from a border element; `None` from a missing one.
fn brc97(e: Option<&Element>) -> Result<[u8; 8], SaveError> {
    let Some(e) = e else {
        return Ok([0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    };
    let kind = brc_kind(e.attr("w:val").unwrap_or("single"))?;
    let cv = color(e.attr("w:color"))?;
    let width = attr_i32(e, "w:sz").unwrap_or(4).clamp(0, 255) as u8;
    let space = attr_i32(e, "w:space").unwrap_or(0).clamp(0, 31) as u8;
    Ok([cv[0], cv[1], cv[2], cv[3], width, kind, space, 0])
}

/// The 16 `ico` colours of a `Brc80`.
const ICO: [&str; 17] = [
    "auto", "000000", "0000FF", "00FFFF", "00FF00", "FF00FF", "FF0000", "FFFF00", "FFFFFF",
    "000080", "008080", "008000", "800080", "800000", "808000", "808080", "C0C0C0",
];

/// A `Brc80` (4 bytes) from a cell border; the nil border (inherit) when it is missing.
fn brc80(e: Option<&Element>) -> Result<[u8; 4], SaveError> {
    let Some(e) = e else {
        return Ok([0xFF; 4]);
    };
    let kind = brc_kind(e.attr("w:val").unwrap_or("single"))?;
    let c = e.attr("w:color").unwrap_or("auto").to_ascii_uppercase();
    let ico = ICO
        .iter()
        .position(|i| i.eq_ignore_ascii_case(&c))
        .ok_or_else(|| unsupported(format!("a cell border in colour {c}")))?;
    let width = attr_i32(e, "w:sz").unwrap_or(4).clamp(0, 255) as u8;
    let space = attr_i32(e, "w:space").unwrap_or(0).clamp(0, 31) as u8;
    Ok([width, kind, ico as u8, space])
}

/// Checks that `pr` holds only the children `known`.
fn only(pr: Option<&Element>, known: &[&str], what: &str) -> Result<(), SaveError> {
    if let Some(bad) = pr
        .into_iter()
        .flat_map(|p| p.elements())
        .find(|e| !known.contains(&e.name.as_str()))
    {
        return Err(unsupported(format!("{what} {}", bad.name)));
    }
    Ok(())
}

/// The row-end PAPX `grpprl` of `row` in `table`, encoded from the docx properties.
pub(super) fn row_grpprl(table: &twin::Table, row: &twin::Row) -> Result<Vec<u8>, SaveError> {
    let tpr = table.pr.as_ref();
    only(
        tpr,
        &[
            "w:tblStyle",
            "w:tblW",
            "w:jc",
            "w:tblInd",
            "w:tblBorders",
            "w:tblLayout",
            "w:tblCellMar",
            "w:tblLook",
        ],
        "the table property",
    )?;
    only(
        row.pr.as_ref(),
        &["w:trHeight", "w:tblHeader", "w:cantSplit"],
        "the row property",
    )?;
    if row.cells.len() > MAX_CELLS {
        return Err(unsupported(format!("a row of {} cells", row.cells.len())));
    }
    let tchild = |n: &str| tpr.and_then(|p| p.child(n));
    let gap = dxa(tchild("w:tblCellMar").and_then(|m| m.child("w:left").or(m.child("w:start"))))
        .unwrap_or(GAP);
    let ind = dxa(tchild("w:tblInd")).unwrap_or(0);

    // Cell boundaries and TC80s.
    let mut centers = vec![ind - gap];
    let mut tcs = Vec::with_capacity(row.cells.len() * 20);
    let mut shading: Vec<[u8; 10]> = Vec::new();
    for (col, cell) in row.cells.iter().enumerate() {
        let pr = cell.pr.as_ref();
        only(
            pr,
            &[
                "w:tcW",
                "w:gridSpan",
                "w:vMerge",
                "w:tcBorders",
                "w:shd",
                "w:vAlign",
            ],
            "the cell property",
        )?;
        let child = |n: &str| pr.and_then(|p| p.child(n));
        let span = child("w:gridSpan")
            .and_then(|s| attr_i32(s, "w:val"))
            .unwrap_or(1);
        if span != 1 || child("w:vMerge").is_some() {
            return Err(merge());
        }
        let width = dxa(child("w:tcW"))
            .filter(|w| *w > 0)
            .or_else(|| table.grid.get(col).copied())
            .unwrap_or(2000);
        let last = *centers.last().unwrap_or(&0);
        let next = last.saturating_add(width).clamp(-31680, 31680);
        centers.push(next);
        let valign = match child("w:vAlign").and_then(|v| v.attr("w:val")) {
            Some("center") => 1u16,
            Some("bottom") => 2,
            _ => 0,
        };
        tcs.extend_from_slice(&(valign << 7).to_le_bytes());
        tcs.extend_from_slice(&0u16.to_le_bytes());
        let b = child("w:tcBorders");
        for side in [
            ["w:top", "w:top"],
            ["w:left", "w:start"],
            ["w:bottom", "w:bottom"],
            ["w:right", "w:end"],
        ] {
            let e = b.and_then(|b| b.child(side[0]).or(b.child(side[1])));
            tcs.extend_from_slice(&brc80(e)?);
        }
        let mut shd = [0u8; 10];
        shd[0..4].copy_from_slice(&[0, 0, 0, 0xFF]);
        shd[4..8].copy_from_slice(&[0, 0, 0, 0xFF]);
        if let Some(s) = child("w:shd") {
            if !matches!(s.attr("w:val"), None | Some("clear" | "nil")) {
                return Err(unsupported("a patterned cell shading"));
            }
            if let Some(f) = s.attr("w:fill").filter(|f| *f != "auto") {
                shd[4..8].copy_from_slice(&color(Some(&f.to_ascii_uppercase()))?);
            }
        }
        shading.push(shd);
    }
    let mut def = vec![row.cells.len() as u8];
    for c in &centers {
        def.extend_from_slice(&(*c as i16).to_le_bytes());
    }
    def.extend_from_slice(&tcs);

    let mut g = Vec::new();
    put(&mut g, IN_TABLE, &[1]);
    put(&mut g, TTP, &[1]);
    put(&mut g, ITAP, &1i32.to_le_bytes());
    put_var(&mut g, 0xD608, &def);
    put(&mut g, 0x9602, &(gap as i16).to_le_bytes());
    match tchild("w:jc").and_then(|j| j.attr("w:val")) {
        Some("center") => put(&mut g, 0x5400, &1u16.to_le_bytes()),
        Some("right" | "end") => put(&mut g, 0x5400, &2u16.to_le_bytes()),
        _ => {}
    }
    // Table borders: the docx ones, or single lines for a table style (the grid look).
    let borders = tchild("w:tblBorders");
    if borders.is_some() || tchild("w:tblStyle").is_some() {
        let single = crate::ods::dom::parse(b"<b w:val=\"single\" w:sz=\"4\"/>").ok();
        let mut arg = Vec::with_capacity(48);
        for side in [
            ["w:top", "w:top"],
            ["w:left", "w:start"],
            ["w:bottom", "w:bottom"],
            ["w:right", "w:end"],
            ["w:insideH", "w:insideH"],
            ["w:insideV", "w:insideV"],
        ] {
            let e = match borders {
                Some(b) => b.child(side[0]).or(b.child(side[1])),
                None => single.as_ref(),
            };
            arg.extend_from_slice(&brc97(e)?);
        }
        put_var(&mut g, 0xD613, &arg);
    }
    if shading.iter().any(|s| s[4..8] != [0, 0, 0, 0xFF]) {
        if shading.len() * 10 > 255 {
            return Err(unsupported(format!(
                "shading in a row of {} cells",
                shading.len()
            )));
        }
        put_var(&mut g, 0xD612, &shading.concat());
    }
    let rpr = |n: &str| row.pr.as_ref().and_then(|p| p.child(n));
    if let Some(h) = rpr("w:trHeight") {
        let v = attr_i32(h, "w:val").unwrap_or(0).clamp(0, 31680) as i16;
        let v = if h.attr("w:hRule") == Some("exact") {
            -v
        } else {
            v
        };
        put(&mut g, 0x9407, &v.to_le_bytes());
    }
    for (n, op) in [("w:cantSplit", 0x3403u16), ("w:tblHeader", 0x3404)] {
        if let Some(e) = rpr(n) {
            let on = !matches!(e.attr("w:val"), Some("0" | "false" | "off"));
            put(&mut g, op, &[on as u8]);
        }
    }
    Ok(g)
}
