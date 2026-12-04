//! BIFF12 parsed formulas ([MS-XLSB] 2.2.2, 2.5.97) to A1 formula text without the leading
//! `=`. The tokens are BIFF8's with wider fields: rows are 32-bit, columns 14 bits plus the
//! two relative flags, names 32-bit. Extra data (`rgcb`) follows the tokens for array
//! constants and memory areas. Any token not handled here fails the whole formula with its
//! name; the caller then keeps the cached value.

use super::records::Rd;
use crate::xls::col_name;
use crate::xls::formula::{error_text, number_text, sheet_quote};
use crate::xls::functions;

/// Last row and column of a BIFF12 sheet.
pub(crate) const MAX_ROW: u32 = 1_048_575;
pub(crate) const MAX_COL: u32 = 16_383;

/// What an external-sheet entry's supporting book is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Sup {
    /// This workbook (BrtSupSelf, BrtSupSame).
    Own,
    /// Another workbook, DDE or OLE link.
    External,
}

/// What a formula's references resolve against.
pub(crate) struct Ctx<'a> {
    /// Every sheet name, in workbook order.
    pub sheets: &'a [String],
    /// Defined names in BrtName order (`ptgName` indexes are one-based).
    pub names: &'a [String],
    /// BrtExternSheet entries: (supporting book, first sheet, last sheet).
    pub xti: &'a [(u32, i32, i32)],
    pub sups: &'a [Sup],
    /// The cell the formula belongs to; relative `ptgRefN`/`ptgAreaN` offsets are from here.
    pub base: (u32, u32),
}

/// The anchor of a shared or array formula when the tokens are a single `ptgExp`: its row
/// in the token, its column in the extra data (PtgExtraCol).
pub(crate) fn exp_target(rgce: &[u8], rgcb: &[u8]) -> Option<(u32, u32)> {
    if rgce.len() != 5 || rgce.first() != Some(&0x01) {
        return None;
    }
    let mut t = Rd::new(&rgce[1..]);
    let mut x = Rd::new(rgcb);
    let (row, col) = (t.u32(), x.u32());
    (!x.short).then_some((row, col))
}

/// Decodes `rgce` (with its extra data `rgcb`) to formula text, or names the token that
/// could not be decoded.
pub(crate) fn decode(rgce: &[u8], rgcb: &[u8], ctx: &Ctx) -> Result<String, String> {
    let mut c = Rd::new(rgce);
    let mut ext = Rd::new(rgcb);
    let mut stack: Vec<String> = Vec::new();
    let pop = |stack: &mut Vec<String>| stack.pop().ok_or_else(|| "stackUnderflow".to_string());
    while c.remaining() > 0 {
        let id = c.u8();
        let base = if (0x20..0x80).contains(&id) {
            id & 0x1F | 0x20
        } else {
            id
        };
        match base {
            0x03..=0x11 => {
                let op = [
                    "+", "-", "*", "/", "^", "&", "<", "<=", "=", ">=", ">", "<>", " ", ",", ":",
                ][(base - 3) as usize];
                let b = pop(&mut stack)?;
                let a = pop(&mut stack)?;
                stack.push(format!("{a}{op}{b}"));
            }
            0x12 | 0x13 => {
                let a = pop(&mut stack)?;
                stack.push(format!("{}{a}", if base == 0x12 { "+" } else { "-" }));
            }
            0x14 => {
                let a = pop(&mut stack)?;
                stack.push(format!("{a}%"));
            }
            0x15 => {
                let a = pop(&mut stack)?;
                stack.push(format!("({a})"));
            }
            0x16 => stack.push(String::new()),
            0x17 => {
                let cch = c.u16() as usize;
                stack.push(quote(&c.utf16(cch)));
            }
            0x19 => {
                let kind = c.u8();
                let w = c.u16();
                if kind & 0x04 != 0 {
                    c.skip(2 * (w as usize + 1));
                } else if kind & 0x10 != 0 {
                    let a = pop(&mut stack)?;
                    stack.push(format!("SUM({a})"));
                }
            }
            0x1C => stack.push(error_text(c.u8()).to_string()),
            0x1D => stack.push(if c.u8() != 0 { "TRUE" } else { "FALSE" }.to_string()),
            0x1E => stack.push(c.u16().to_string()),
            0x1F => stack.push(number_text(c.f64())),
            0x20 => {
                c.skip(14);
                stack.push(array_constant(&mut ext)?);
            }
            0x21 => {
                let index = c.u16();
                let (name, argc) = lookup(index).ok_or_else(|| format!("func#{index}"))?;
                let argc = argc.ok_or_else(|| format!("func#{index}"))?;
                call(&mut stack, name, argc as usize)?;
            }
            0x22 => {
                let argc = (c.u8() & 0x7F) as usize;
                let tab = c.u16();
                if tab & 0x8000 != 0 {
                    return Err(format!("cefunc#{}", tab & 0x7FFF));
                }
                if tab == 255 {
                    if argc == 0 || stack.len() < argc {
                        return Err("stackUnderflow".to_string());
                    }
                    let name = stack.remove(stack.len() - argc);
                    call(&mut stack, &name, argc - 1)?;
                } else {
                    let (name, _) = lookup(tab).ok_or_else(|| format!("func#{tab}"))?;
                    call(&mut stack, name, argc)?;
                }
            }
            0x23 => {
                let index = c.u32() as usize;
                let name = ctx
                    .names
                    .get(index.wrapping_sub(1))
                    .ok_or_else(|| "ptgName".to_string())?;
                stack.push(name.clone());
            }
            0x24 | 0x2C => {
                let (row, col) = (c.u32(), c.u16());
                stack.push(cell_ref(row, col, base == 0x2C, ctx)?);
            }
            0x25 | 0x2D => {
                let (r1, r2, c1, c2) = (c.u32(), c.u32(), c.u16(), c.u16());
                stack.push(area_ref(r1, r2, c1, c2, base == 0x2D, ctx)?);
            }
            0x26 => {
                c.skip(6);
                let n = ext.u32() as usize;
                ext.skip(n.saturating_mul(16));
            }
            0x27 | 0x28 => c.skip(6),
            0x29 | 0x2E | 0x2F => c.skip(2),
            0x2A => {
                c.skip(6);
                stack.push("#REF!".to_string());
            }
            0x2B => {
                c.skip(12);
                stack.push("#REF!".to_string());
            }
            0x39 => {
                let (ixti, iname) = (c.u16(), c.u32() as usize);
                stack.push(extern_name(ixti, iname, ctx)?);
            }
            0x3A | 0x3C => {
                let ixti = c.u16();
                let (row, col) = (c.u32(), c.u16());
                let sheets = sheet_prefix(ixti, ctx)?;
                stack.push(match sheets {
                    Some(prefix) if base == 0x3A => {
                        format!("{prefix}{}", cell_ref(row, col, false, ctx)?)
                    }
                    _ => "#REF!".to_string(),
                });
            }
            0x3B | 0x3D => {
                let ixti = c.u16();
                let (r1, r2, c1, c2) = (c.u32(), c.u32(), c.u16(), c.u16());
                let sheets = sheet_prefix(ixti, ctx)?;
                stack.push(match sheets {
                    Some(prefix) if base == 0x3B => {
                        format!("{prefix}{}", area_ref(r1, r2, c1, c2, false, ctx)?)
                    }
                    _ => "#REF!".to_string(),
                });
            }
            0x01 => return Err("ptgExp".to_string()),
            0x02 => return Err("ptgTbl".to_string()),
            0x18 => return Err(format!("ptg18:{:02X}", c.u8())),
            _ => return Err(format!("ptg{id:02X}")),
        }
        if c.short || ext.short {
            return Err("truncated".to_string());
        }
    }
    match (stack.pop(), stack.is_empty()) {
        (Some(text), true) => Ok(text),
        _ => Err("unbalancedStack".to_string()),
    }
}

fn call(stack: &mut Vec<String>, name: &str, argc: usize) -> Result<(), String> {
    if stack.len() < argc {
        return Err("stackUnderflow".to_string());
    }
    let args = stack.split_off(stack.len() - argc);
    stack.push(format!("{name}({})", args.join(",")));
    Ok(())
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Row and column of a reference; `rel` resolves `ptgRefN`-style offsets from the base cell.
fn resolve(row: u32, col: u16, rel: bool, ctx: &Ctx) -> Result<(u32, u32, bool, bool), String> {
    let (row_rel, col_rel) = (col & 0x8000 != 0, col & 0x4000 != 0);
    let r = if rel && row_rel {
        (ctx.base.0 as i64 + row as i32 as i64).rem_euclid(MAX_ROW as i64 + 1) as u32
    } else {
        row
    };
    let c = if rel && col_rel {
        // 14-bit signed offset.
        let off = (((col & 0x3FFF) << 2) as i16 >> 2) as i64;
        (ctx.base.1 as i64 + off).rem_euclid(MAX_COL as i64 + 1) as u32
    } else {
        (col & 0x3FFF) as u32
    };
    if r > MAX_ROW || c > MAX_COL {
        return Err("badRef".to_string());
    }
    Ok((r, c, row_rel, col_rel))
}

fn dollar(relative: bool) -> &'static str {
    if relative {
        ""
    } else {
        "$"
    }
}

fn cell_ref(row: u32, col: u16, rel: bool, ctx: &Ctx) -> Result<String, String> {
    let (r, c, row_rel, col_rel) = resolve(row, col, rel, ctx)?;
    Ok(format!(
        "{}{}{}{}",
        dollar(col_rel),
        col_name(c),
        dollar(row_rel),
        r + 1
    ))
}

fn area_ref(r1: u32, r2: u32, c1: u16, c2: u16, rel: bool, ctx: &Ctx) -> Result<String, String> {
    let (ra, ca, rra, cra) = resolve(r1, c1, rel, ctx)?;
    let (rb, cb, rrb, crb) = resolve(r2, c2, rel, ctx)?;
    if ra == 0 && rb == MAX_ROW && !(rel && (rra || rrb)) {
        return Ok(format!(
            "{}{}:{}{}",
            dollar(cra),
            col_name(ca),
            dollar(crb),
            col_name(cb)
        ));
    }
    if ca == 0 && cb == MAX_COL && !(rel && (cra || crb)) {
        return Ok(format!(
            "{}{}:{}{}",
            dollar(rra),
            ra + 1,
            dollar(rrb),
            rb + 1
        ));
    }
    Ok(format!(
        "{}:{}",
        cell_ref(r1, c1, rel, ctx)?,
        cell_ref(r2, c2, rel, ctx)?
    ))
}

/// `Sheet1!`, `'My sheet'!` or `Sheet1:Sheet3!` for an external-sheet index; `None` when
/// the sheet was deleted. References into other workbooks are unsupported.
fn sheet_prefix(ixti: u16, ctx: &Ctx) -> Result<Option<String>, String> {
    let &(sup, first, last) = ctx
        .xti
        .get(ixti as usize)
        .ok_or_else(|| "externSheet".to_string())?;
    if ctx.sups.get(sup as usize) != Some(&Sup::Own) {
        return Err("externalRef".to_string());
    }
    let name = |i: i32| ctx.sheets.get(usize::try_from(i).ok()?).cloned();
    let (Some(a), Some(b)) = (name(first), name(last)) else {
        return Ok(None);
    };
    let text = if a == b { a } else { format!("{a}:{b}") };
    Ok(Some(format!("{}!", sheet_quote(&text))))
}

fn extern_name(ixti: u16, iname: usize, ctx: &Ctx) -> Result<String, String> {
    let &(sup, _, _) = ctx
        .xti
        .get(ixti as usize)
        .ok_or_else(|| "externSheet".to_string())?;
    match ctx.sups.get(sup as usize) {
        Some(Sup::Own) => ctx.names.get(iname.wrapping_sub(1)).cloned(),
        _ => None,
    }
    .ok_or_else(|| "externalName".to_string())
}

/// `{1,2;"a",TRUE}` from PtgExtraArray: rows, columns, then one SerAr per item.
fn array_constant(ext: &mut Rd) -> Result<String, String> {
    let rows = ext.u32() as usize;
    let cols = ext.u32() as usize;
    // Every item takes at least two bytes.
    if rows == 0 || cols == 0 || rows.saturating_mul(cols) > ext.remaining() / 2 {
        return Err("truncated".to_string());
    }
    let mut out = String::from("{");
    for r in 0..rows {
        if r > 0 {
            out.push(';');
        }
        for col in 0..cols {
            if col > 0 {
                out.push(',');
            }
            match ext.u8() {
                0x00 => out.push_str(&number_text(ext.f64())),
                0x01 => {
                    let cch = ext.u16() as usize;
                    out.push_str(&quote(&ext.utf16(cch)));
                }
                0x02 => out.push_str(if ext.u8() != 0 { "TRUE" } else { "FALSE" }),
                0x04 => {
                    out.push_str(error_text(ext.u8()));
                    ext.skip(3);
                }
                t => return Err(format!("arrayItem{t:02X}")),
            }
        }
    }
    if ext.short {
        return Err("truncated".to_string());
    }
    out.push('}');
    Ok(out)
}

/// Function name and fixed argument count of an Ftab index: BIFF8's table, then the
/// functions Excel 2007 added to BIFF12 (indexes 368–484, [MS-XLSB] 2.5.97.10).
pub(crate) fn lookup(index: u16) -> Option<(&'static str, Option<u8>)> {
    if index < 368 {
        return functions::lookup(index);
    }
    // Functions with a fixed argument count (stored with `ptgFunc`); the rest are variable.
    const FIXED: [(u16, u8); 13] = [
        (385, 1),
        (392, 1),
        (393, 1),
        (399, 1),
        (415, 1),
        (416, 1),
        (417, 2),
        (420, 1),
        (421, 1),
        (422, 2),
        (449, 2),
        (450, 2),
        (480, 2),
    ];
    let name = *FTAB_2007.get(index.checked_sub(368)? as usize)?;
    let argc = FIXED.iter().find(|f| f.0 == index).map(|f| f.1);
    Some((name, argc))
}

const FTAB_2007: [&str; 117] = [
    "BAHTTEXT",
    "THAIDAYOFWEEK",
    "THAIDIGIT",
    "THAIMONTHOFYEAR",
    "THAINUMSOUND",
    "THAINUMSTRING",
    "THAISTRINGLENGTH",
    "ISTHAIDIGIT",
    "ROUNDBAHTDOWN",
    "ROUNDBAHTUP",
    "THAIYEAR",
    "RTD",
    "CUBEVALUE",
    "CUBEMEMBER",
    "CUBEMEMBERPROPERTY",
    "CUBERANKEDMEMBER",
    "HEX2BIN",
    "HEX2DEC",
    "HEX2OCT",
    "DEC2BIN",
    "DEC2HEX",
    "DEC2OCT",
    "OCT2BIN",
    "OCT2HEX",
    "OCT2DEC",
    "BIN2DEC",
    "BIN2OCT",
    "BIN2HEX",
    "IMSUB",
    "IMDIV",
    "IMPOWER",
    "IMABS",
    "IMSQRT",
    "IMLN",
    "IMLOG2",
    "IMLOG10",
    "IMSIN",
    "IMCOS",
    "IMEXP",
    "IMARGUMENT",
    "IMCONJUGATE",
    "IMAGINARY",
    "IMREAL",
    "COMPLEX",
    "IMSUM",
    "IMPRODUCT",
    "SERIESSUM",
    "FACTDOUBLE",
    "SQRTPI",
    "QUOTIENT",
    "DELTA",
    "GESTEP",
    "ISEVEN",
    "ISODD",
    "MROUND",
    "ERF",
    "ERFC",
    "BESSELJ",
    "BESSELK",
    "BESSELY",
    "BESSELI",
    "XIRR",
    "XNPV",
    "PRICEMAT",
    "YIELDMAT",
    "INTRATE",
    "RECEIVED",
    "DISC",
    "PRICEDISC",
    "YIELDDISC",
    "TBILLEQ",
    "TBILLPRICE",
    "TBILLYIELD",
    "PRICE",
    "YIELD",
    "DOLLARDE",
    "DOLLARFR",
    "NOMINAL",
    "EFFECT",
    "CUMPRINC",
    "CUMIPMT",
    "EDATE",
    "EOMONTH",
    "YEARFRAC",
    "COUPDAYBS",
    "COUPDAYS",
    "COUPDAYSNC",
    "COUPNCD",
    "COUPNUM",
    "COUPPCD",
    "DURATION",
    "MDURATION",
    "ODDLPRICE",
    "ODDLYIELD",
    "ODDFPRICE",
    "ODDFYIELD",
    "RANDBETWEEN",
    "WEEKNUM",
    "AMORDEGRC",
    "AMORLINC",
    "CONVERT",
    "ACCRINT",
    "ACCRINTM",
    "WORKDAY",
    "NETWORKDAYS",
    "GCD",
    "MULTINOMIAL",
    "LCM",
    "FVSCHEDULE",
    "CUBEKPIMEMBER",
    "CUBESET",
    "CUBESETCOUNT",
    "IFERROR",
    "COUNTIFS",
    "SUMIFS",
    "AVERAGEIF",
    "AVERAGEIFS",
];
