//! The owner's move, resize and delete of one picture, shape, group or chart on a `.xls`
//! sheet (X2P-F4d), done on the BIFF records themselves so everything else stays byte for
//! byte:
//!
//! - a move rewrites the shape's `OfficeArtClientAnchorSheet` (cells and offsets) in place;
//!   no record changes length;
//! - a delete cuts the shape's `SpContainer` (or a group's `SpgrContainer`) out of the sheet's
//!   MSODRAWING records, shortens the containers around it, lowers the drawing's shape count,
//!   drops its OBJ and TXO records (with their CONTINUE records) and an embedded chart
//!   substream, and sets its picture's BSE reference count to 0; the sheet is reassembled
//!   (INDEX and DBCELL offsets) with every other record copied.
//!
//! The result is re-read before it is returned: it must convert, the OOXML gate must find
//! nothing changed on its twin outside that sheet's drawing, and the twin's anchors must be
//! the old ones with only this one moved or gone. Refused with a Vietnamese reason, leaving
//! the file as it was: a protected workbook, a chart sheet, a drawing laid out in records we
//! do not split safely, a picture another shape shares, a note.

use std::collections::HashMap;

use super::anchors::client_anchors;
use super::globals::{self, SheetKind};
use super::save::{substream, Raw, SaveError, SaveReport};
use super::structure::{records, Rec, Wb};
use super::{pictures, pictures_out, sheet, Report};
use crate::edit::{Edited, EditedXls};
use crate::odraw::records::{self as art, types as od};
use crate::odraw::{Drawing, Limits, Shape};
use crate::xlsx::drawing_edit::{anchors_of, Corner, Placement};
use crate::xlsx::recalc::RecalcStats;
use crate::xlsx::scope::{EditScope, Obj};

/// What to do with the drawing object.
#[derive(Clone, Copy, Debug)]
pub enum DrawingEdit<'p> {
    /// Move or resize it to this box.
    Move(&'p Placement),
    /// Remove it.
    Delete,
}

const MSODRAWING: u16 = 0x00EC;
const MSODRAWINGGROUP: u16 = 0x00EB;
const CONTINUE: u16 = 0x003C;
const OBJ: u16 = 0x005D;
const TXO: u16 = 0x01B6;
/// `ot` of a note's OBJ.
const OT_NOTE: u16 = 0x19;
/// The stable code of a refusal; the reason is shown to the owner as it is.
pub const REFUSED: &str = "xls_drawing_unsupported";

const LAYOUT: &str =
    "Hình trên sheet này được lưu theo cách AMBA chưa sửa an toàn được trong file .xls.";

fn refuse(reason: &str) -> SaveError {
    SaveError {
        code: REFUSED,
        reason: reason.to_string(),
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn put_u32(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

/// Bytes spread over records, joined: where each record's body starts in them.
struct Joined {
    /// (record index, offset of its body in `bytes`).
    pieces: Vec<(usize, usize)>,
    bytes: Vec<u8>,
}

impl Joined {
    fn of(stream: &[u8], recs: &[Raw], pick: impl Fn(usize, &Raw) -> bool) -> Joined {
        let mut j = Joined {
            pieces: Vec::new(),
            bytes: Vec::new(),
        };
        for (i, r) in recs.iter().enumerate() {
            if pick(i, r) {
                j.pieces.push((i, j.bytes.len()));
                j.bytes.extend_from_slice(r.body(stream));
            }
        }
        j
    }

    /// The stream position of joined offset `o`.
    fn position(&self, recs: &[Raw], o: usize) -> usize {
        let k = self.pieces.partition_point(|&(_, start)| start <= o) - 1;
        let (i, start) = self.pieces[k];
        recs[i].start + 4 + (o - start)
    }

    /// Writes `bytes` at joined offset `o` into `stream`.
    fn patch(&self, stream: &mut [u8], recs: &[Raw], o: usize, bytes: &[u8]) {
        for (k, b) in bytes.iter().enumerate() {
            stream[self.position(recs, o + k)] = *b;
        }
    }
}

/// Edits drawing object `anchor` (its index among the sheet's anchors in the twin, as the
/// grid reports it) of `sheet` in the `.xls` `input`.
pub fn edit_drawing(
    input: &[u8],
    sheet: &str,
    anchor: u32,
    edit: DrawingEdit<'_>,
) -> Result<EditedXls, SaveError> {
    edit_drawing_with(input, sheet, anchor, edit, |_| {})
}

/// [`edit_drawing`] with `tamper` changing the saved file before it is verified (tests).
pub fn edit_drawing_with(
    input: &[u8],
    sheet_name: &str,
    anchor: u32,
    edit: DrawingEdit<'_>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, SaveError> {
    if crate::offcrypto::unlock_default(input).is_some() {
        return Err(refuse(
            "File .xls có mật khẩu: AMBA chưa sửa hình trong file này.",
        ));
    }
    let stream = super::workbook(input)?;
    let book = globals::read(&stream)?;
    let names: Vec<String> = book.sheets.iter().map(|s| s.name.clone()).collect();
    let meta = book
        .sheets
        .iter()
        .find(|m| m.name == sheet_name)
        .ok_or_else(|| missing(sheet_name, anchor))?;
    if meta.kind != SheetKind::Worksheet {
        return Err(refuse(
            "Biểu đồ của chart sheet chưa di chuyển hay xoá được trong file .xls.",
        ));
    }
    let parsed = sheet::read(&stream, meta, &book, &names, &mut Report::default())?;
    let mut art_reader = pictures::Pictures::new(book.palette.clone(), book.drawing_group.len());
    let store = pictures::store(&book.drawing_group);
    let pics = art_reader.read(&store, &parsed.drawing, &parsed.objects);
    let spid = pics
        .get(anchor as usize)
        .ok_or_else(|| missing(sheet_name, anchor))?
        .spid;
    let recs = substream(&stream, meta.offset)?;
    let drawing = Joined::of(&stream, &recs, |_, r| r.depth == 1 && r.id == MSODRAWING);
    if drawing.bytes != parsed.drawing {
        return Err(refuse(LAYOUT));
    }
    let limits = Limits::default();
    let top = art::parse(&drawing.bytes, 0, &limits).map_err(|_| refuse(LAYOUT))?;
    let dg = top
        .iter()
        .find(|r| r.rec_type == od::DG_CONTAINER)
        .ok_or_else(|| refuse(LAYOUT))?;
    let d = Drawing::read(dg);
    let shape = d
        .shapes()
        .find(|s| s.spid == spid && spid != 0)
        .ok_or_else(|| refuse(LAYOUT))?;
    let span = (shape.offset, shape.offset + shape.raw.len());
    let (out_stream, applied) = match edit {
        DrawingEdit::Move(p) => (
            move_shape(&stream, &recs, &drawing, span, &parsed, p)?,
            format!("moved drawing object {anchor} on '{sheet_name}'"),
        ),
        DrawingEdit::Delete => (
            delete_shape(&stream, &book, &recs, &drawing, span, shape, sheet_name)?,
            format!("deleted drawing object {anchor} on '{sheet_name}'"),
        ),
    };
    let file = crate::cfb::Compound::open(input, &crate::cfb::Limits::default())
        .map_err(|e| SaveError::from(super::XlsError::Corrupt(e.to_string())))?;
    let mut writer = crate::cfb::Writer::copy_of(&file)
        .map_err(|e| SaveError::from(super::XlsError::Corrupt(e.to_string())))?;
    writer.replace("Workbook", out_stream);
    let mut bytes = writer
        .finish()
        .map_err(|e| SaveError::from(super::XlsError::Corrupt(e.to_string())))?;
    tamper(&mut bytes);
    verify(input, bytes, sheet_name, anchor, edit, applied)
}

fn missing(sheet: &str, anchor: u32) -> SaveError {
    SaveError {
        code: "xls_edit_failed",
        reason: format!("no drawing object {anchor} on sheet '{sheet}'"),
    }
}

/// Rewrites the client anchor of the shape at `span` of the drawing to `p`.
fn move_shape(
    stream: &[u8],
    recs: &[Raw],
    drawing: &Joined,
    (s, e): (usize, usize),
    parsed: &sheet::Sheet,
    p: &Placement,
) -> Result<Vec<u8>, SaveError> {
    if !p.valid() {
        return Err(refuse("Kích thước hình không hợp lệ."));
    }
    let at = client_anchors(&drawing.bytes)
        .map_err(|_| refuse(LAYOUT))?
        .into_iter()
        .find(|&a| a > s && a + 18 <= e)
        .ok_or_else(|| refuse(LAYOUT))?;
    let corner = |c: &Corner| -> Result<[u16; 4], SaveError> {
        if c.col > 255 || c.row > 65_535 {
            return Err(refuse(
                "Hình vượt quá giới hạn 256 cột, 65.536 dòng của file .xls.",
            ));
        }
        let (col, row) = (c.col as u16, c.row as u16);
        let units = |px: f64, size: f64, max: f64| {
            if size > 0.0 {
                (px / size * (max + 1.0)).round().clamp(0.0, max) as u16
            } else {
                0
            }
        };
        let dx = units(c.dx, pictures_out::col_px(parsed, col), 1023.0);
        let dy = units(c.dy, pictures_out::row_px(parsed, row), 255.0);
        Ok([col, dx, row, dy])
    };
    let mut fields = Vec::with_capacity(16);
    for v in corner(&p.from)?.into_iter().chain(corner(&p.to)?) {
        fields.extend(v.to_le_bytes());
    }
    let mut out = stream.to_vec();
    drawing.patch(&mut out, recs, at + 2, &fields);
    Ok(out)
}

/// Picture indexes a shape and its members show.
fn pibs(s: &Shape<'_>, out: &mut Vec<u32>) {
    out.extend(s.pib());
    for c in &s.children {
        pibs(c, out);
    }
}

/// Counts of `SpContainer` and `ClientTextbox` records in `bytes`, walked flat.
fn counts(bytes: &[u8]) -> (usize, usize) {
    let (mut shapes, mut boxes) = (0, 0);
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let kind = u16_at(bytes, at + 2);
        let len = u32_at(bytes, at + 4) as usize;
        if kind == od::SP_CONTAINER {
            shapes += 1;
        }
        if kind == od::CLIENT_TEXTBOX {
            boxes += 1;
        }
        at += if bytes[at] & 0x0F == 0x0F { 8 } else { 8 + len };
    }
    (shapes, boxes)
}

/// Removes the shape at `span` with its records (see the module docs).
fn delete_shape(
    stream: &[u8],
    book: &globals::Book,
    recs: &[Raw],
    drawing: &Joined,
    (s, e): (usize, usize),
    shape: &Shape<'_>,
    sheet_name: &str,
) -> Result<Vec<u8>, SaveError> {
    // The records after the last drawing piece that ended inside the shape are its own.
    let starts: HashMap<usize, usize> = drawing.pieces.iter().copied().collect();
    let mut drop = vec![false; recs.len()];
    let (mut objs, mut txos, mut cur) = (0, 0, 0);
    for (i, r) in recs.iter().enumerate() {
        if let Some(&start) = starts.get(&i) {
            cur = start + (r.end - r.start - 4);
            continue;
        }
        if !(cur > s && cur <= e) {
            continue;
        }
        let own = match r.id {
            _ if r.depth > 1 => true,
            OBJ => {
                if u16_at(r.body(stream), 4) == OT_NOTE {
                    return Err(refuse(
                        "Ghi chú (comment) không xoá được theo cách này trong file .xls.",
                    ));
                }
                objs += 1;
                true
            }
            TXO => {
                txos += 1;
                true
            }
            CONTINUE => i > 0 && drop[i - 1],
            _ => false,
        };
        drop[i] = own;
    }
    let (shapes, boxes) = counts(&drawing.bytes[s..e]);
    if objs != shapes || txos != boxes {
        return Err(refuse(LAYOUT));
    }

    // The picture's BSE: refused when another shape shares it, else no longer referenced.
    let mut out = stream.to_vec();
    let mut used = Vec::new();
    pibs(shape, &mut used);
    if !used.is_empty() {
        let globals_recs = substream(stream, 0)?;
        let group = Joined::of(stream, &globals_recs, |i, r| {
            r.id == MSODRAWINGGROUP
                || (r.id == CONTINUE
                    && i > 0
                    && matches!(globals_recs[i - 1].id, MSODRAWINGGROUP | CONTINUE))
        });
        if group.bytes != book.drawing_group {
            return Err(refuse(LAYOUT));
        }
        let bses = bse_offsets(&group.bytes);
        for pib in used {
            let Some(&at) = bses.get(pib as usize - 1) else {
                continue;
            };
            let refs = u32_at(&group.bytes, at + 24);
            if refs > 1 {
                return Err(refuse(
                    "Ảnh này dùng chung dữ liệu với hình khác trong file .xls nên chưa xoá được.",
                ));
            }
            group.patch(&mut out, &globals_recs, at + 24, &0u32.to_le_bytes());
        }
    }

    // The drawing without the shape: shorter containers around it, fewer shapes in FDG.
    let cut = (e - s) as u32;
    let mut j = drawing.bytes.clone();
    let mut at = 0;
    while at + 8 <= j.len() && at < s {
        let container = j[at] & 0x0F == 0x0F;
        let len = u32_at(&j, at + 4) as usize;
        if container && at + 8 + len >= e {
            put_u32(&mut j, at + 4, len as u32 - cut);
        }
        if u16_at(&j, at + 2) == od::FDG && len >= 8 {
            let csp = u32_at(&j, at + 8).saturating_sub(shapes as u32);
            put_u32(&mut j, at + 8, csp);
        }
        at += if container { 8 } else { 8 + len };
    }
    let mut bodies: HashMap<usize, Vec<u8>> = HashMap::new();
    for (k, &(i, start)) in drawing.pieces.iter().enumerate() {
        let end = drawing.pieces.get(k + 1).map_or(j.len(), |&(_, next)| next);
        let mut body = j[start..end.min(s).max(start)].to_vec();
        body.extend_from_slice(&j[e.max(start).min(end)..end]);
        bodies.insert(i, body);
    }

    let mut wb = Wb::parse(&out)?;
    let index = wb.index_of(sheet_name)?;
    let old = records(&wb.sheets[index].bytes)?;
    if old.len() != recs.len() {
        return Err(refuse(LAYOUT));
    }
    let kept: Vec<(Rec, u32)> = old
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop[*i])
        .filter_map(|(i, (mut r, depth))| match bodies.remove(&i) {
            Some(b) if b.is_empty() => None,
            Some(b) => {
                r.body = b;
                Some((r, depth))
            }
            None => Some((r, depth)),
        })
        .collect();
    wb.sheets[index].set(&kept);
    wb.assemble()
}

/// Body offsets of the BSE records in the drawing group, in order (pib 1 is the first).
fn bse_offsets(group: &[u8]) -> Vec<usize> {
    let limits = Limits::default();
    let Ok(top) = art::parse(group, 0, &limits) else {
        return Vec::new();
    };
    top.iter()
        .filter(|r| r.rec_type == od::DGG_CONTAINER)
        .flat_map(|r| r.children.iter())
        .filter(|r| r.rec_type == od::BSTORE_CONTAINER)
        .flat_map(|r| r.children.iter())
        .map(|r| r.offset + 8)
        .collect()
}

/// Re-reads the saved file (see the module docs).
fn verify(
    input: &[u8],
    bytes: Vec<u8>,
    sheet: &str,
    anchor: u32,
    edit: DrawingEdit<'_>,
    applied: String,
) -> Result<EditedXls, SaveError> {
    let rejected = |reason: String| SaveError {
        code: "gate_bin_rejected",
        reason,
    };
    let before = super::convert(input)?.xlsx;
    let after = super::convert(&bytes)
        .map_err(|e| rejected(format!("the saved .xls does not read back: {e}")))?
        .xlsx;
    let mut scope = EditScope::default();
    scope.object(sheet, Obj::Charts);
    let gate = crate::gate::verify_xlsx_edit(&before, &after, &scope);
    if !gate.ok {
        return Err(rejected(gate.problems.join("; ")));
    }
    let was = anchors_of(&before, sheet).map_err(rejected)?;
    let now = anchors_of(&after, sheet).map_err(rejected)?;
    let i = anchor as usize;
    let ok = match edit {
        DrawingEdit::Move(p) => {
            let mark = |c: &Corner| format!("col>{}</xdr:col>", c.col);
            now.len() == was.len()
                && (0..was.len()).all(|k| k == i || now[k] == was[k])
                && now.get(i).is_some_and(|a| {
                    a.contains(&mark(&p.from))
                        && a.contains(&format!("row>{}</xdr:row>", p.from.row))
                })
        }
        DrawingEdit::Delete => {
            let mut expected = was.clone();
            expected.remove(i);
            now == expected
        }
    };
    if !ok {
        return Err(rejected(format!(
            "the drawings of '{sheet}' changed beyond object {anchor}"
        )));
    }
    Ok(EditedXls {
        bytes,
        twin: Edited {
            bytes: after,
            scope,
            applied: vec![applied],
            recalc: RecalcStats::default(),
        },
        report: SaveReport::default(),
        gate,
    })
}
