//! One worksheet substream: cells, formulas, rows, columns, merges and the frozen pane.

use std::collections::{BTreeMap, HashMap};

use super::chart::chart_of;
use super::globals::{Book, SheetMeta};
use super::records::{Cursor, Record, Records};
use super::{a1, formula, Report, Unsupported, XlsError};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Blank,
    Number(f64),
    /// Index into the shared string table.
    Shared(u32),
    Text(String),
    Bool(bool),
    Error(u8),
}

pub enum Formula {
    Plain(String),
    /// Array formula anchored on this cell, with its range in A1.
    Array(String, String),
}

pub struct Cell {
    pub xf: u16,
    pub value: Value,
    pub formula: Option<Formula>,
}

#[derive(Default, Clone, Copy)]
pub struct Row {
    pub height: u16,
    pub custom: bool,
    pub hidden: bool,
    pub xf: Option<u16>,
}

pub struct Col {
    pub first: u16,
    pub last: u16,
    pub width: u16,
    pub xf: u16,
    pub hidden: bool,
}

pub struct Sheet {
    pub cells: BTreeMap<(u32, u16), Cell>,
    pub rows: BTreeMap<u32, Row>,
    pub cols: Vec<Col>,
    /// (first row, last row, first col, last col), inclusive.
    pub merges: Vec<(u32, u32, u16, u16)>,
    /// Frozen (columns, rows).
    pub frozen: Option<(u16, u16)>,
    pub show_grid: bool,
    pub default_row_height: Option<u16>,
    /// The default row height was set by the user (DEFAULTROWHEIGHT / BrtWsFmtInfo
    /// `fUnsynced`): `customHeight` on `sheetFormatPr`.
    pub default_row_custom: bool,
    /// DEFCOLWIDTH: the default column in characters, padding excluded (`baseColWidth`).
    pub default_col_width: Option<u16>,
    /// STANDARDWIDTH: the default column in 1/256 characters, padding included
    /// (`defaultColWidth`); it wins over DEFCOLWIDTH.
    pub standard_width: Option<u16>,
    /// The `MSODRAWING` records of the sheet joined: its drawing (shapes and anchors).
    pub drawing: Vec<u8>,
    /// Pictures, text boxes and simple shapes read from [`Sheet::drawing`].
    pub pictures: Vec<super::pictures::Picture>,
    /// OBJ and TXO records: object kinds and text box texts (X2P-F4).
    pub objects: super::text_boxes::ObjectRecords,
    /// Conditional formats, for the twin to draw (X2P-F3).
    pub cond_formats: Vec<super::cond_formats::CondFormat>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            cells: BTreeMap::new(),
            rows: BTreeMap::new(),
            cols: Vec::new(),
            merges: Vec::new(),
            frozen: None,
            show_grid: true,
            default_row_height: None,
            default_row_custom: false,
            default_col_width: None,
            standard_width: None,
            drawing: Vec::new(),
            pictures: Vec::new(),
            objects: Default::default(),
            cond_formats: Vec::new(),
        }
    }
}

/// A FORMULA record before its shared or array formula is known.
struct Pending {
    row: u32,
    col: u16,
    rgce: Vec<u8>,
    extra: Vec<u8>,
}

/// SHRFMLA / ARRAY body: (first row, last row, first col, last col), tokens, extra data.
struct Block {
    range: (u32, u32, u16, u16),
    rgce: Vec<u8>,
    extra: Vec<u8>,
    array: bool,
}

pub fn read(
    stream: &[u8],
    meta: &SheetMeta,
    book: &Book,
    names: &[String],
    report: &mut Report,
) -> Result<Sheet, XlsError> {
    let mut sheet = Sheet::default();
    let mut pending: Vec<Pending> = Vec::new();
    let mut blocks: HashMap<(u32, u16), Block> = HashMap::new();
    let mut string_for: Option<(u32, u16)> = None;
    let mut frozen_flag = false;
    let mut pane: Option<(u16, u16)> = None;
    let mut records = Records::new(stream, meta.offset);
    match records.next() {
        Some(Ok(r)) if r.id == 0x0809 => {}
        _ => {
            return Err(XlsError::Corrupt(format!(
                "sheet {} has no BOF record",
                meta.name
            )))
        }
    }
    let mut depth = 0;
    let mut cf_records: Vec<(u16, Vec<u8>)> = Vec::new();
    // An embedded chart's substream (BOF of type chart … EOF), read when it ends.
    let mut substream: Vec<Record<'static>> = Vec::new();
    for (n, rec) in records.enumerate() {
        // A preview's deadline or cancel (`crate::preview`).
        if crate::preview::guard::expired_every(n, 4096) {
            return Err(XlsError::Corrupt(
                "stopped: the preview deadline passed or it was cancelled".into(),
            ));
        }
        let rec = rec?;
        let mut c = Cursor::of(&rec);
        if depth > 0 {
            match rec.id {
                0x0809 => depth += 1,
                0x000A => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                // The sheet's drawing may go on in a CONTINUE right after the chart's EOF.
                sheet.drawing.extend_from_slice(&rec.data);
                sheet.objects.charts.push(chart_of(&substream, book, names));
                substream.clear();
            } else {
                substream.push(rec.into_owned());
            }
            continue;
        }
        match rec.id {
            0x0809 => depth = 1,
            0x000A => break,
            0x00EC => sheet.drawing.extend_from_slice(&rec.data),
            0x005D | 0x01B6 => {
                // A drawing longer than its MSODRAWING goes on in CONTINUE records after the
                // OBJ or after the TXO's own text and runs: those parts start with an
                // OfficeArt record header and belong to the drawing.
                let own = rec
                    .breaks
                    .iter()
                    .position(|&b| {
                        rec.data.get(b + 2..b + 4).is_some_and(|t| {
                            (0xF000..=0xF122).contains(&u16::from_le_bytes([t[0], t[1]]))
                        })
                    })
                    .unwrap_or(rec.breaks.len());
                let end = rec.breaks.get(own).copied().unwrap_or(rec.data.len());
                if rec.id == 0x005D {
                    sheet.objects.obj(&rec.data[..end]);
                } else {
                    sheet.objects.txo(&rec.data[..end], &rec.breaks[..own]);
                }
                sheet.drawing.extend_from_slice(&rec.data[end..]);
            }
            0x0203 => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                put(&mut sheet, row, col, xf, Value::Number(c.f64()));
            }
            0x027E => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                put(&mut sheet, row, col, xf, Value::Number(rk(c.u32())));
            }
            0x00BD => {
                let (row, first) = (c.u16() as u32, c.u16());
                let n = c.remaining().saturating_sub(2) / 6;
                for i in 0..n {
                    let xf = c.u16();
                    put(
                        &mut sheet,
                        row,
                        first + i as u16,
                        xf,
                        Value::Number(rk(c.u32())),
                    );
                }
            }
            0x00FD => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                put(&mut sheet, row, col, xf, Value::Shared(c.u32()));
            }
            0x0204 | 0x00D6 => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                put(&mut sheet, row, col, xf, Value::Text(c.string16()));
            }
            0x0205 => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                let (v, is_err) = (c.u8(), c.u8());
                put(
                    &mut sheet,
                    row,
                    col,
                    xf,
                    if is_err != 0 {
                        Value::Error(v)
                    } else {
                        Value::Bool(v != 0)
                    },
                );
            }
            0x0201 => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                put(&mut sheet, row, col, xf, Value::Blank);
            }
            0x00BE => {
                let (row, first) = (c.u16() as u32, c.u16());
                let n = c.remaining().saturating_sub(2) / 2;
                for i in 0..n {
                    let xf = c.u16();
                    put(&mut sheet, row, first + i as u16, xf, Value::Blank);
                }
            }
            0x0006 => {
                let (row, col, xf) = (c.u16() as u32, c.u16(), c.u16());
                let raw = c.bytes(8);
                c.skip(6);
                let cce = c.u16() as usize;
                let rgce = c.bytes(cce).to_vec();
                let extra = c.bytes(c.remaining()).to_vec();
                let value = if raw.len() == 8 && raw[6] == 0xFF && raw[7] == 0xFF {
                    match raw[0] {
                        0 => {
                            string_for = Some((row, col));
                            Value::Text(String::new())
                        }
                        1 => Value::Bool(raw[2] != 0),
                        2 => Value::Error(raw[2]),
                        _ => Value::Text(String::new()),
                    }
                } else {
                    let mut b = [0u8; 8];
                    b[..raw.len()].copy_from_slice(raw);
                    Value::Number(f64::from_le_bytes(b))
                };
                put(&mut sheet, row, col, xf, value);
                pending.push(Pending {
                    row,
                    col,
                    rgce,
                    extra,
                });
            }
            0x0207 => {
                if let Some(at) = string_for.take() {
                    if let Some(cell) = sheet.cells.get_mut(&at) {
                        cell.value = Value::Text(c.string16());
                    }
                }
            }
            0x04BC | 0x0221 => {
                let array = rec.id == 0x0221;
                let range = (c.u16() as u32, c.u16() as u32, c.u8() as u16, c.u8() as u16);
                c.skip(if array { 6 } else { 2 });
                let cce = c.u16() as usize;
                let rgce = c.bytes(cce).to_vec();
                let extra = c.bytes(c.remaining()).to_vec();
                blocks.insert(
                    (range.0, range.2),
                    Block {
                        range,
                        rgce,
                        extra,
                        array,
                    },
                );
            }
            0x0208 => {
                let row = c.u16() as u32;
                c.skip(4);
                let height = c.u16();
                c.skip(4);
                let grbit = c.u32();
                sheet.rows.insert(
                    row,
                    Row {
                        height: height & 0x7FFF,
                        custom: grbit & 0x40 != 0,
                        hidden: grbit & 0x20 != 0,
                        xf: (grbit & 0x80 != 0).then_some((grbit >> 16 & 0x0FFF) as u16),
                    },
                );
            }
            0x007D => {
                let (first, last, width, xf, grbit) = (c.u16(), c.u16(), c.u16(), c.u16(), c.u16());
                sheet.cols.push(Col {
                    first,
                    last: last.min(255),
                    width,
                    xf,
                    hidden: grbit & 1 != 0,
                });
            }
            0x0055 => sheet.default_col_width = Some(c.u16()),
            0x0099 => sheet.standard_width = Some(c.u16()),
            0x0225 => {
                sheet.default_row_custom = c.u16() & 0x01 != 0;
                sheet.default_row_height = Some(c.u16());
            }
            0x00E5 => {
                let n = c.u16();
                for _ in 0..n {
                    let (r1, r2, c1, c2) = (c.u16() as u32, c.u16() as u32, c.u16(), c.u16());
                    sheet.merges.push((r1, r2, c1, c2));
                }
            }
            0x023E => {
                let grbit = c.u16();
                sheet.show_grid = grbit & 0x02 != 0;
                frozen_flag = grbit & 0x08 != 0;
            }
            0x0041 => pane = Some((c.u16(), c.u16())),
            id if super::cond_formats::wanted(id) => cf_records.push((id, rec.data.to_vec())),
            _ => {}
        }
    }
    sheet.cond_formats = super::cond_formats::read(&cf_records, book, names);
    if frozen_flag {
        sheet.frozen = pane.filter(|&(x, y)| x > 0 || y > 0);
    }
    resolve(
        &mut sheet, pending, &blocks, book, names, &meta.name, report,
    );
    Ok(sheet)
}

fn put(sheet: &mut Sheet, row: u32, col: u16, xf: u16, value: Value) {
    sheet.cells.insert(
        (row, col),
        Cell {
            xf,
            value,
            formula: None,
        },
    );
}

/// Most blocks looked at for formulas that name another cell than the first of theirs, which
/// only a few files have; the cells after that keep their values without the formula.
const MAX_LOOKUPS: usize = 100_000_000;

/// Decodes every formula; shared and array formulas through their anchor's block.
fn resolve(
    sheet: &mut Sheet,
    pending: Vec<Pending>,
    blocks: &HashMap<(u32, u16), Block>,
    book: &Book,
    names: &[String],
    sheet_name: &str,
    report: &mut Report,
) {
    let mut left = MAX_LOOKUPS;
    for p in pending {
        let ctx = formula::Ctx {
            book,
            sheet_names: names,
            base: (p.row, p.col),
        };
        let decoded = match formula::exp_target(&p.rgce) {
            Some(anchor) => match blocks.get(&anchor).or_else(|| {
                let inside = |b: &&Block, (r, c): (u32, u16)| {
                    (b.range.0..=b.range.1).contains(&r) && (b.range.2..=b.range.3).contains(&c)
                };
                left = left.checked_sub(blocks.len())?;
                blocks
                    .values()
                    .find(|b| inside(b, anchor) && inside(b, (p.row, p.col)))
            }) {
                Some(b) if b.array => {
                    if (p.row, p.col) != (b.range.0, b.range.2) {
                        continue;
                    }
                    let range = format!(
                        "{}:{}",
                        a1(b.range.0, b.range.2 as u32),
                        a1(b.range.1, b.range.3 as u32)
                    );
                    formula::decode(&b.rgce, &b.extra, &ctx).map(|t| Formula::Array(t, range))
                }
                Some(b) => formula::decode(&b.rgce, &b.extra, &ctx).map(Formula::Plain),
                None => Err("ptgExp without SHRFMLA/ARRAY".to_string()),
            },
            None => formula::decode(&p.rgce, &p.extra, &ctx).map(Formula::Plain),
        };
        match decoded {
            Ok(f) => {
                if let Some(cell) = sheet.cells.get_mut(&(p.row, p.col)) {
                    cell.formula = Some(f);
                }
            }
            Err(token) => report.unsupported.push(Unsupported {
                sheet: sheet_name.to_string(),
                cell: a1(p.row, p.col as u32),
                token,
            }),
        }
    }
}

/// RK number: 30-bit integer or the top 30 bits of an f64, optionally divided by 100.
pub fn rk(v: u32) -> f64 {
    let n = if v & 2 != 0 {
        ((v as i32) >> 2) as f64
    } else {
        f64::from_bits(((v & 0xFFFF_FFFC) as u64) << 32)
    };
    if v & 1 != 0 {
        n / 100.0
    } else {
        n
    }
}
