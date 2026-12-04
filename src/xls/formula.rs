//! BIFF8 parsed formulas (`rgce`, [MS-XLS] 2.5.198) to A1 formula text without the leading
//! `=`. The token stream is RPN with explicit parentheses (`ptgParen`), so operators are
//! printed in order without re-deriving precedence. Any token not handled here fails the
//! whole formula with its name; the caller then keeps the cached value.

use super::col_name;
use super::functions;
use super::globals::{Book, SupBook};
use super::records::Cursor;

pub struct Ctx<'a> {
    pub book: &'a Book,
    pub sheet_names: &'a [String],
    /// The cell the formula belongs to; relative `ptgRefN`/`ptgAreaN` offsets are from here.
    pub base: (u32, u16),
}

/// The anchor of a shared or array formula when the tokens are a single `ptgExp`.
pub fn exp_target(rgce: &[u8]) -> Option<(u32, u16)> {
    (rgce.first() == Some(&0x01) && rgce.len() >= 5).then(|| {
        (
            u16::from_le_bytes([rgce[1], rgce[2]]) as u32,
            u16::from_le_bytes([rgce[3], rgce[4]]),
        )
    })
}

pub fn decode(rgce: &[u8], extra: &[u8], ctx: &Ctx) -> Result<String, String> {
    let mut c = Cursor::new(rgce);
    let mut ext = Cursor::new(extra);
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
                let s = c.short_string();
                stack.push(quote(&s));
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
                c.skip(7);
                stack.push(array_constant(&mut ext)?);
            }
            0x21 => {
                let index = c.u16();
                let (name, argc) =
                    functions::lookup(index).ok_or_else(|| format!("func#{index}"))?;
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
                    let (name, _) = functions::lookup(tab).ok_or_else(|| format!("func#{tab}"))?;
                    call(&mut stack, name, argc)?;
                }
            }
            0x23 => {
                let index = c.u32() as usize;
                let name = ctx
                    .book
                    .names
                    .get(index.wrapping_sub(1))
                    .ok_or_else(|| "ptgName".to_string())?;
                stack.push(name.name.clone());
            }
            0x24 | 0x2C => {
                let (row, col) = (c.u16(), c.u16());
                stack.push(cell_ref(row, col, base == 0x2C, ctx));
            }
            0x25 | 0x2D => {
                let (r1, r2, c1, c2) = (c.u16(), c.u16(), c.u16(), c.u16());
                stack.push(area_ref(r1, r2, c1, c2, base == 0x2D, ctx));
            }
            0x26..=0x28 => c.skip(6),
            0x29 | 0x2E | 0x2F => c.skip(2),
            0x2A => {
                c.skip(4);
                stack.push("#REF!".to_string());
            }
            0x2B => {
                c.skip(8);
                stack.push("#REF!".to_string());
            }
            0x39 => {
                let (ixti, iname) = (c.u16(), c.u16() as usize);
                c.skip(2);
                stack.push(extern_name(ixti, iname, ctx)?);
            }
            0x3A | 0x3C => {
                let ixti = c.u16();
                let (row, col) = (c.u16(), c.u16());
                let sheets = sheet_prefix(ixti, ctx)?;
                // Excel shows `Sheet2!#REF!`; the xlsx path writes `#REF!`, and so do we.
                stack.push(if base == 0x3C || sheets.is_none() {
                    "#REF!".to_string()
                } else {
                    format!(
                        "{}{}",
                        sheets.unwrap_or_default(),
                        cell_ref(row, col, false, ctx)
                    )
                });
            }
            0x3B | 0x3D => {
                let ixti = c.u16();
                let (r1, r2, c1, c2) = (c.u16(), c.u16(), c.u16(), c.u16());
                let sheets = sheet_prefix(ixti, ctx)?;
                stack.push(if base == 0x3D || sheets.is_none() {
                    "#REF!".to_string()
                } else {
                    format!(
                        "{}{}",
                        sheets.unwrap_or_default(),
                        area_ref(r1, r2, c1, c2, false, ctx)
                    )
                });
            }
            0x01 => return Err("ptgExp".to_string()),
            0x02 => return Err("ptgTbl".to_string()),
            0x18 => return Err(format!("ptg18:{:02X}", c.u8())),
            _ => return Err(format!("ptg{id:02X}")),
        }
        if c.short {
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

pub fn error_text(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        0x2B => "#GETTING_DATA",
        _ => "#N/A",
    }
}

/// The BIFF error code of an error's text; `#N/A` for a text BIFF has no code for (`#SPILL!`,
/// `#CALC!`, ...). Only the defined codes are searched: [`error_text`] reads any other code
/// as `#N/A` too, which must not be written back (BIN20: `#N/A` was saved as 0x01).
pub(crate) fn error_code(text: &str) -> u8 {
    const CODES: [u8; 8] = [0x00, 0x07, 0x0F, 0x17, 0x1D, 0x24, 0x2A, 0x2B];
    CODES
        .into_iter()
        .find(|&c| error_text(c) == text)
        .unwrap_or(0x2A)
}

/// Excel's text for a number literal: shortest round-trip digits, `E+nn` for big or small.
pub fn number_text(v: f64) -> String {
    let plain = format!("{v}");
    if plain.len() <= 16 {
        return plain;
    }
    let sci = format!("{v:E}");
    match sci.split_once('E') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}E+{e}"),
        Some((m, e)) => format!("{m}E{e}"),
        None => sci,
    }
}

/// Row and column of a reference; `rel` resolves `ptgRefN`-style offsets from the base cell.
fn resolve(row: u16, col: u16, rel: bool, ctx: &Ctx) -> (u32, u32, bool, bool) {
    let (row_rel, col_rel) = (col & 0x8000 != 0, col & 0x4000 != 0);
    let r = if rel && row_rel {
        (ctx.base.0 as i64 + row as i16 as i64).rem_euclid(65536) as u32
    } else {
        row as u32
    };
    let c = if rel && col_rel {
        (ctx.base.1 as i64 + (col & 0xFF) as u8 as i8 as i64).rem_euclid(256) as u32
    } else {
        (col & 0x3FFF) as u32
    };
    (r, c, row_rel, col_rel)
}

fn cell_ref(row: u16, col: u16, rel: bool, ctx: &Ctx) -> String {
    let (r, c, row_rel, col_rel) = resolve(row, col, rel, ctx);
    format!(
        "{}{}{}{}",
        if col_rel { "" } else { "$" },
        col_name(c),
        if row_rel { "" } else { "$" },
        r + 1
    )
}

fn area_ref(r1: u16, r2: u16, c1: u16, c2: u16, rel: bool, ctx: &Ctx) -> String {
    let (ra, ca, rra, cra) = resolve(r1, c1, rel, ctx);
    let (rb, cb, rrb, crb) = resolve(r2, c2, rel, ctx);
    let dollar = |relative: bool| if relative { "" } else { "$" };
    if ra == 0 && rb == 65535 && !(rel && (rra || rrb)) {
        return format!(
            "{}{}:{}{}",
            dollar(cra),
            col_name(ca),
            dollar(crb),
            col_name(cb)
        );
    }
    if ca == 0 && cb == 255 && !(rel && (cra || crb)) {
        return format!("{}{}:{}{}", dollar(rra), ra + 1, dollar(rrb), rb + 1);
    }
    format!(
        "{}:{}",
        cell_ref(r1, c1, rel, ctx),
        cell_ref(r2, c2, rel, ctx)
    )
}

/// `Sheet1!`, `'My sheet'!` or `Sheet1:Sheet3!` for an EXTERNSHEET index; `None` when the
/// sheet was deleted. References into other workbooks are unsupported.
fn sheet_prefix(ixti: u16, ctx: &Ctx) -> Result<Option<String>, String> {
    let &(book, first, last) = ctx
        .book
        .externsheets
        .get(ixti as usize)
        .ok_or_else(|| "externSheet".to_string())?;
    if !matches!(ctx.book.supbooks.get(book as usize), Some(SupBook::Own)) {
        return Err("externalRef".to_string());
    }
    let name = |i: i16| ctx.sheet_names.get(usize::try_from(i).ok()?).cloned();
    let (Some(a), Some(b)) = (name(first), name(last)) else {
        return Ok(None);
    };
    let text = if a == b { a } else { format!("{a}:{b}") };
    Ok(Some(format!("{}!", sheet_quote(&text))))
}

pub fn sheet_quote(name: &str) -> String {
    let plain = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == ':')
        && !looks_like_ref(name);
    if plain {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn looks_like_ref(name: &str) -> bool {
    let letters = name.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    letters > 0
        && letters <= 3
        && name.len() > letters
        && name[letters..].chars().all(|c| c.is_ascii_digit())
}

fn extern_name(ixti: u16, iname: usize, ctx: &Ctx) -> Result<String, String> {
    let &(book, _, _) = ctx
        .book
        .externsheets
        .get(ixti as usize)
        .ok_or_else(|| "externSheet".to_string())?;
    match ctx.book.supbooks.get(book as usize) {
        Some(SupBook::Own) => ctx
            .book
            .names
            .get(iname.wrapping_sub(1))
            .map(|n| n.name.clone()),
        Some(SupBook::AddIn(names)) => names.get(iname.wrapping_sub(1)).cloned(),
        _ => None,
    }
    .ok_or_else(|| "externalName".to_string())
}

/// `{1,2;"a",TRUE}` from the extra data that follows the tokens.
fn array_constant(ext: &mut Cursor) -> Result<String, String> {
    let cols = ext.u8() as usize + 1;
    let rows = ext.u16() as usize + 1;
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
                0x00 => ext.skip(8),
                0x01 => out.push_str(&number_text(ext.f64())),
                0x02 => out.push_str(&quote(&ext.string16())),
                0x04 => {
                    out.push_str(if ext.u8() != 0 { "TRUE" } else { "FALSE" });
                    ext.skip(7);
                }
                0x10 => {
                    out.push_str(error_text(ext.u8()));
                    ext.skip(7);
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
