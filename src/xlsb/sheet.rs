//! One worksheet part (`xl/worksheets/sheetN.bin`): cells, formulas, rows, columns, merges,
//! the view (gridlines, frozen pane) and the default row height, into the BIFF8 sheet model.

use std::collections::HashMap;

use super::ptg12::{self, Ctx, Sup, MAX_COL, MAX_ROW};
use super::records::{known, rt, Rd, Records};
use super::{Report, Unsupported, XlsbError};
use crate::xls::a1;
use crate::xls::sheet::{rk, Cell, Col, Formula, Row, Sheet, Value};

/// Most cells kept in one workbook.
pub(super) const MAX_CELLS: usize = 10_000_000;

/// What formulas resolve against, shared by every sheet of the workbook.
pub(super) struct Refs<'a> {
    pub sheets: &'a [String],
    pub names: &'a [String],
    pub xti: &'a [(u32, i32, i32)],
    pub sups: &'a [Sup],
}

impl Refs<'_> {
    fn ctx(&self, base: (u32, u32)) -> Ctx<'_> {
        Ctx {
            sheets: self.sheets,
            names: self.names,
            xti: self.xti,
            sups: self.sups,
            base,
        }
    }
}

/// Counts and limits of the workbook being read.
pub(super) struct Budget {
    pub cells: usize,
    pub xfs: usize,
    pub strings: usize,
}

/// A cell formula before its shared or array formula is known.
struct Pending {
    at: (u32, u32),
    rgce: Vec<u8>,
    rgcb: Vec<u8>,
}

/// BrtShrFmla / BrtArrFmla: (first row, last row, first col, last col), tokens, extra data.
struct Block {
    range: (u32, u32, u32, u32),
    rgce: Vec<u8>,
    rgcb: Vec<u8>,
    array: bool,
}

/// CellParsedFormula and its kin: token count, tokens, extra-data size, extra data.
fn parsed_formula(c: &mut Rd) -> (Vec<u8>, Vec<u8>) {
    let cce = c.u32() as usize;
    let rgce = c.bytes(cce).to_vec();
    let cb = c.u32() as usize;
    (rgce, c.bytes(cb).to_vec())
}

fn rfx(c: &mut Rd) -> (u32, u32, u32, u32) {
    (c.u32(), c.u32(), c.u32(), c.u32())
}

fn corrupt(name: &str, what: &str) -> XlsbError {
    XlsbError::Corrupt(format!("sheet {name}: {what}"))
}

pub(super) fn read(
    data: &[u8],
    name: &str,
    refs: &Refs,
    budget: &mut Budget,
    report: &mut Report,
) -> Result<Sheet, XlsbError> {
    let mut sheet = Sheet::default();
    let mut pending: Vec<Pending> = Vec::new();
    let mut blocks: HashMap<(u32, u32), Block> = HashMap::new();
    let mut row = 0u32;
    let mut last_col = u32::MAX;
    let mut views = 0usize;
    for (n, rec) in Records::new(data).enumerate() {
        // A preview's deadline or cancel (`crate::preview`).
        if crate::preview::guard::expired_every(n, 4096) {
            return Err(XlsbError::Corrupt(
                "stopped: the preview deadline passed or it was cancelled".into(),
            ));
        }
        let rec = rec?;
        let t = rec.rt;
        let mut c = Rd::new(data.get(rec.body.clone()).unwrap_or_default());
        match t {
            rt::ROW_HDR => {
                row = c.u32();
                let ixfe = c.u32();
                let height = c.u16();
                c.skip(1);
                let flags = c.u8();
                if row > MAX_ROW {
                    return Err(corrupt(name, "row out of range"));
                }
                last_col = u32::MAX;
                let info = Row {
                    height,
                    custom: flags & 0x20 != 0,
                    hidden: flags & 0x10 != 0,
                    xf: (flags & 0x40 != 0).then(|| xf_of(ixfe, budget)),
                };
                if info.custom || info.hidden || info.xf.is_some() {
                    sheet.rows.insert(row, info);
                }
            }
            0x0001..=0x000B | 0x000C..=0x0012 | rt::CELL_RSTRING => {
                let short = (rt::SHORT_BLANK..=rt::SHORT_ISST).contains(&t);
                let col = if short {
                    last_col.wrapping_add(1)
                } else {
                    c.u32()
                };
                let xf = xf_of(c.u32() & 0x00FF_FFFF, budget);
                if col > MAX_COL {
                    return Err(corrupt(name, "column out of range"));
                }
                last_col = col;
                let value = match t {
                    rt::CELL_BLANK | rt::SHORT_BLANK => Value::Blank,
                    rt::CELL_RK | rt::SHORT_RK => Value::Number(rk(c.u32())),
                    rt::CELL_ERROR | rt::SHORT_ERROR | rt::FMLA_ERROR => Value::Error(c.u8()),
                    rt::CELL_BOOL | rt::SHORT_BOOL | rt::FMLA_BOOL => Value::Bool(c.u8() != 0),
                    rt::CELL_REAL | rt::SHORT_REAL | rt::FMLA_NUM => Value::Number(c.f64()),
                    rt::CELL_ST | rt::SHORT_ST | rt::FMLA_STRING => Value::Text(c.wide()),
                    rt::CELL_RSTRING => {
                        c.skip(1);
                        Value::Text(c.wide())
                    }
                    _ => {
                        let i = c.u32();
                        if i as usize >= budget.strings {
                            return Err(corrupt(name, "shared string index out of range"));
                        }
                        Value::Shared(i)
                    }
                };
                if (rt::FMLA_STRING..=rt::FMLA_ERROR).contains(&t) {
                    c.skip(2);
                    let (rgce, rgcb) = parsed_formula(&mut c);
                    pending.push(Pending {
                        at: (row, col),
                        rgce,
                        rgcb,
                    });
                }
                if budget.cells >= MAX_CELLS {
                    return Err(XlsbError::Corrupt(format!("more than {MAX_CELLS} cells")));
                }
                budget.cells += 1;
                sheet.cells.insert(
                    (row, col as u16),
                    Cell {
                        xf,
                        value,
                        formula: None,
                    },
                );
            }
            rt::SHR_FMLA | rt::ARR_FMLA => {
                let array = t == rt::ARR_FMLA;
                let range = rfx(&mut c);
                if array {
                    c.skip(1);
                }
                let (rgce, rgcb) = parsed_formula(&mut c);
                blocks.insert(
                    (range.0, range.2),
                    Block {
                        range,
                        rgce,
                        rgcb,
                        array,
                    },
                );
            }
            rt::COL_INFO => {
                let (first, last) = (c.u32(), c.u32());
                let (width, ixfe, flags) = (c.u32(), c.u32(), c.u16());
                if first > last || last > MAX_COL {
                    return Err(corrupt(name, "column range out of range"));
                }
                sheet.cols.push(Col {
                    first: first as u16,
                    last: last as u16,
                    width: width.min(u16::MAX as u32) as u16,
                    xf: xf_of(ixfe, budget),
                    hidden: flags & 1 != 0,
                });
            }
            rt::MERGE_CELL => {
                let (r1, r2, c1, c2) = rfx(&mut c);
                if r1 > r2 || c1 > c2 || r2 > MAX_ROW || c2 > MAX_COL {
                    return Err(corrupt(name, "merge out of range"));
                }
                sheet.merges.push((r1, r2, c1 as u16, c2 as u16));
            }
            rt::BEGIN_WS_VIEW => {
                if views == 0 {
                    sheet.show_grid = c.u16() & 0x04 != 0;
                }
                views += 1;
            }
            rt::PANE if views == 1 => {
                let (x, y) = (c.f64(), c.f64());
                c.skip(12);
                let flags = c.u8();
                let ok = |v: f64, max: f64| v.is_finite() && (0.0..=max).contains(&v);
                if flags & 1 != 0 && ok(x, MAX_COL as f64) && ok(y, u16::MAX as f64) {
                    let (x, y) = (x as u16, y as u16);
                    sheet.frozen = (x > 0 || y > 0).then_some((x, y));
                }
            }
            rt::WS_FMT_INFO => {
                // dxGCol (0xFFFFFFFF: not set), cchDefColWidth, miyDefRwHeight, flags.
                let dx = c.u32();
                c.skip(2);
                sheet.default_row_height = Some(c.u16());
                if c.remaining() >= 2 {
                    sheet.default_row_custom = c.u16() & 0x01 != 0;
                }
                if let Ok(dx) = u16::try_from(dx) {
                    sheet.standard_width = Some(dx);
                }
            }
            rt::HLINK => {}
            _ if !known(t) => report.opaque_records += 1,
            _ => {}
        }
        if c.short {
            return Err(corrupt(name, &format!("record 0x{t:04X} is truncated")));
        }
    }
    resolve(&mut sheet, pending, &blocks, refs, name, report);
    Ok(sheet)
}

/// A cell XF index, 0 when it is not in the styles part.
fn xf_of(ixfe: u32, budget: &Budget) -> u16 {
    if (ixfe as usize) < budget.xfs {
        u16::try_from(ixfe).unwrap_or(0)
    } else {
        0
    }
}

/// Most blocks looked at for formulas that name another cell than the first of theirs, which
/// only a few files have; the cells after that keep their values without the formula.
const MAX_LOOKUPS: usize = 100_000_000;

/// Decodes every formula; shared and array formulas through their anchor's block.
fn resolve(
    sheet: &mut Sheet,
    pending: Vec<Pending>,
    blocks: &HashMap<(u32, u32), Block>,
    refs: &Refs,
    name: &str,
    report: &mut Report,
) {
    let inside = |b: &Block, (r, c): (u32, u32)| {
        (b.range.0..=b.range.1).contains(&r) && (b.range.2..=b.range.3).contains(&c)
    };
    let mut left = MAX_LOOKUPS;
    for p in pending {
        let ctx = refs.ctx(p.at);
        let decoded = match ptg12::exp_target(&p.rgce, &p.rgcb) {
            Some(anchor) => match blocks.get(&anchor).or_else(|| {
                left = left.checked_sub(blocks.len())?;
                blocks
                    .values()
                    .find(|b| inside(b, anchor) && inside(b, p.at))
            }) {
                Some(b) if b.array => {
                    if p.at != (b.range.0, b.range.2) {
                        continue;
                    }
                    let range =
                        format!("{}:{}", a1(b.range.0, b.range.2), a1(b.range.1, b.range.3));
                    ptg12::decode(&b.rgce, &b.rgcb, &ctx).map(|t| Formula::Array(t, range))
                }
                Some(b) => ptg12::decode(&b.rgce, &b.rgcb, &ctx).map(Formula::Plain),
                None => Err("ptgExp without BrtShrFmla/BrtArrFmla".to_string()),
            },
            None => ptg12::decode(&p.rgce, &p.rgcb, &ctx).map(Formula::Plain),
        };
        match decoded {
            Ok(f) => {
                if let Some(cell) = sheet.cells.get_mut(&(p.at.0, p.at.1 as u16)) {
                    cell.formula = Some(f);
                }
            }
            Err(token) => report.unsupported.push(Unsupported {
                sheet: name.to_string(),
                cell: a1(p.at.0, p.at.1),
                token,
            }),
        }
    }
}
