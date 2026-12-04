//! The workbook globals substream: sheets, shared strings, fonts, formats, XFs, palette,
//! external sheet references and defined names.

use super::records::{Cursor, Records};
use super::xf_ext::{self, XfColors};
use super::{formula, Report, Unsupported, XlsError};
use crate::xlsx::style_table::Theme;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetKind {
    Worksheet,
    Chart,
    Macro,
}

pub struct SheetMeta {
    pub name: String,
    /// 0 visible, 1 hidden, 2 very hidden.
    pub state: u8,
    pub kind: SheetKind,
    /// Stream offset of the sheet's BOF record.
    pub offset: usize,
}

pub struct RichText {
    pub text: String,
    /// (first character, BIFF font index) per run.
    pub runs: Vec<(u16, u16)>,
}

#[derive(Clone)]
pub struct Font {
    pub height: u16,
    pub italic: bool,
    pub strike: bool,
    pub color: u16,
    pub weight: u16,
    pub script: u16,
    pub underline: u8,
    pub family: u8,
    pub charset: u8,
    pub name: String,
}

#[derive(Default, Clone)]
pub struct Xf {
    pub font: u16,
    pub fmt: u16,
    pub locked: bool,
    pub hidden: bool,
    pub h_align: u8,
    pub wrap: bool,
    pub v_align: u8,
    pub rotation: u8,
    pub indent: u8,
    pub shrink: bool,
    pub reading_order: u8,
    /// (line style, colour index) for left, right, top, bottom, diagonal.
    pub borders: [(u8, u16); 5],
    /// bit 0 diagonal down, bit 1 diagonal up.
    pub diagonal: u8,
    pub pattern: u8,
    pub fg: u16,
    pub bg: u16,
    /// Excel 2007+ colours from the XFExt record, drawn instead of the palette ones.
    pub ext: XfColors,
}

pub enum SupBook {
    Own,
    AddIn(Vec<String>),
    External,
}

pub struct DefinedName {
    pub name: String,
    /// One-based sheet index for a sheet-level name, 0 for a workbook name.
    pub sheet: u16,
    pub hidden: bool,
    pub function: bool,
    pub rgce: Vec<u8>,
}

pub struct Book {
    pub date1904: bool,
    pub macros: bool,
    pub sheets: Vec<SheetMeta>,
    pub sst: Vec<RichText>,
    pub fonts: Vec<Font>,
    pub formats: Vec<(u16, String)>,
    pub xfs: Vec<Xf>,
    /// Palette overrides for colour indexes 8..64 (0xRRGGBB).
    pub palette: Vec<u32>,
    pub externsheets: Vec<(u16, i16, i16)>,
    pub supbooks: Vec<SupBook>,
    pub names: Vec<DefinedName>,
    pub active_sheet: u16,
    /// The `MSODRAWINGGROUP` records joined: the drawing group with the BLIP store.
    pub drawing_group: Vec<u8>,
    /// The workbook theme (Theme record) the XFExt theme colours refer to.
    pub theme: Option<Theme>,
}

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;

/// Reads the globals substream at the start of `stream`.
pub fn read(stream: &[u8]) -> Result<Book, XlsError> {
    let mut book = Book {
        date1904: false,
        macros: false,
        sheets: Vec::new(),
        sst: Vec::new(),
        fonts: Vec::new(),
        formats: Vec::new(),
        xfs: Vec::new(),
        palette: DEFAULT_PALETTE.to_vec(),
        externsheets: Vec::new(),
        supbooks: Vec::new(),
        names: Vec::new(),
        active_sheet: 0,
        drawing_group: Vec::new(),
        theme: None,
    };
    let mut theme: Option<Vec<u8>> = None;
    let mut first = true;
    for rec in Records::new(stream, 0) {
        let rec = rec?;
        let mut c = Cursor::of(&rec);
        if first {
            if rec.id != BOF {
                return Err(if matches!(rec.id, 0x0009 | 0x0209 | 0x0409) {
                    XlsError::TooOld
                } else {
                    XlsError::NotXls
                });
            }
            if c.u16() != 0x0600 {
                return Err(XlsError::TooOld);
            }
            first = false;
            continue;
        }
        match rec.id {
            EOF => break,
            0x002F => return Err(XlsError::Encrypted),
            0x0022 => book.date1904 = c.u16() == 1,
            0x00D3 | 0x01BA => book.macros = true,
            0x00EB => book.drawing_group.extend_from_slice(&rec.data),
            0x003D => {
                c.skip(10);
                book.active_sheet = c.u16();
            }
            0x0085 => {
                let offset = c.u32() as usize;
                let state = c.u8() & 3;
                let kind = match c.u8() {
                    0 => SheetKind::Worksheet,
                    2 => SheetKind::Chart,
                    6 => {
                        book.macros = true;
                        continue;
                    }
                    _ => SheetKind::Macro,
                };
                let name = c.short_string();
                book.sheets.push(SheetMeta {
                    name,
                    state,
                    kind,
                    offset,
                });
            }
            0x00FC => {
                c.skip(4);
                let unique = c.i32().max(0) as usize;
                book.sst.reserve(unique.min(1 << 20));
                for _ in 0..unique {
                    if c.remaining() == 0 {
                        break;
                    }
                    let (text, runs) = c.rich_string();
                    book.sst.push(RichText { text, runs });
                }
            }
            0x0031 => {
                let height = c.u16();
                let grbit = c.u16();
                let color = c.u16();
                let weight = c.u16();
                let script = c.u16();
                let underline = c.u8();
                let family = c.u8();
                let charset = c.u8();
                c.skip(1);
                let name = c.short_string();
                book.fonts.push(Font {
                    height,
                    italic: grbit & 0x02 != 0,
                    strike: grbit & 0x08 != 0,
                    color,
                    weight,
                    script,
                    underline,
                    family,
                    charset,
                    name,
                });
            }
            0x041E => {
                let id = c.u16();
                book.formats.push((id, c.string16()));
            }
            0x00E0 => book.xfs.push(xf(&mut c)),
            super::XFEXT => xf_ext::read_xf_ext(&mut book, &rec.data),
            xf_ext::THEME => theme = Some(rec.data.to_vec()),
            xf_ext::CONTINUE_FRT11 => {
                if let Some(t) = theme.as_mut() {
                    t.extend_from_slice(rec.data.get(4..).unwrap_or_default());
                }
            }
            0x0092 => {
                let n = c.u16() as usize;
                for slot in book.palette.iter_mut().take(n.min(56)) {
                    let [r, g, b, _] = c.u32().to_le_bytes();
                    *slot = (r as u32) << 16 | (g as u32) << 8 | b as u32;
                }
            }
            0x01AE => {
                let _tabs = c.u16();
                let kind = c.u16();
                book.supbooks.push(match kind {
                    0x0401 => SupBook::Own,
                    0x3A01 => SupBook::AddIn(Vec::new()),
                    _ => SupBook::External,
                });
            }
            0x0023 => {
                if let Some(SupBook::AddIn(names)) = book.supbooks.last_mut() {
                    c.skip(6);
                    names.push(c.short_string());
                }
            }
            0x0017 => {
                let n = c.u16();
                book.externsheets = (0..n).map(|_| (c.u16(), c.i16(), c.i16())).collect();
            }
            0x0018 => book.names.push(defined_name(&mut c)),
            _ => {}
        }
    }
    if first {
        return Err(XlsError::NotXls);
    }
    book.theme = theme.map(|t| xf_ext::read_theme(&t));
    Ok(book)
}

fn xf(c: &mut Cursor) -> Xf {
    let font = c.u16();
    let fmt = c.u16();
    let prot = c.u16();
    let align = c.u8();
    let rotation = c.u8();
    let indent = c.u8();
    c.skip(1);
    let b1 = c.u32();
    let b2 = c.u32();
    let colors = c.u16();
    let nib = |v: u32, at: u32| (v >> at & 0x0F) as u8;
    let icv = |v: u32, at: u32| (v >> at & 0x7F) as u16;
    Xf {
        font,
        fmt,
        locked: prot & 1 != 0,
        hidden: prot & 2 != 0,
        h_align: align & 7,
        wrap: align & 8 != 0,
        v_align: align >> 4 & 7,
        rotation,
        indent: indent & 0x0F,
        shrink: indent & 0x10 != 0,
        reading_order: indent >> 6 & 3,
        borders: [
            (nib(b1, 0), icv(b1, 16)),
            (nib(b1, 4), icv(b1, 23)),
            (nib(b1, 8), icv(b2, 0)),
            (nib(b1, 12), icv(b2, 7)),
            (nib(b2, 21), icv(b2, 14)),
        ],
        diagonal: (b1 >> 30 & 3) as u8,
        pattern: (b2 >> 26 & 0x3F) as u8,
        fg: colors & 0x7F,
        bg: colors >> 7 & 0x7F,
        ext: XfColors::default(),
    }
}

const BUILTIN_NAMES: [&str; 14] = [
    "_xlnm.Consolidate_Area",
    "_xlnm.Auto_Open",
    "_xlnm.Auto_Close",
    "_xlnm.Extract",
    "_xlnm.Database",
    "_xlnm.Criteria",
    "_xlnm.Print_Area",
    "_xlnm.Print_Titles",
    "_xlnm.Recorder",
    "_xlnm.Data_Form",
    "_xlnm.Auto_Activate",
    "_xlnm.Auto_Deactivate",
    "_xlnm.Sheet_Title",
    "_xlnm._FilterDatabase",
];

fn defined_name(c: &mut Cursor) -> DefinedName {
    let grbit = c.u16();
    c.skip(1);
    let cch = c.u8() as usize;
    let cce = c.u16() as usize;
    c.skip(2);
    let sheet = c.u16();
    c.skip(4);
    let flags = c.u8();
    let raw = c.chars(cch, flags & 1 != 0);
    let name = if grbit & 0x20 != 0 {
        let code = raw
            .chars()
            .next()
            .map(|ch| ch as usize)
            .unwrap_or(usize::MAX);
        BUILTIN_NAMES
            .get(code)
            .map(|s| s.to_string())
            .unwrap_or(raw)
    } else {
        raw
    };
    let rgce = c.bytes(cce).to_vec();
    DefinedName {
        name,
        sheet,
        hidden: grbit & 1 != 0,
        function: grbit & 0x02 != 0,
        rgce,
    }
}

/// A defined name ready for workbook.xml: (name, zero-based local sheet, hidden, formula).
pub struct NameOut {
    pub name: String,
    pub local_sheet: Option<u32>,
    pub hidden: bool,
    pub formula: String,
}

/// Decodes the defined names. Names whose formula cannot be decoded (or macro names) are
/// left out and reported.
pub fn defined_names(book: &Book, sheet_names: &[String], report: &mut Report) -> Vec<NameOut> {
    let mut out = Vec::new();
    for n in &book.names {
        if n.function || n.rgce.is_empty() {
            continue;
        }
        let ctx = formula::Ctx {
            book,
            sheet_names,
            base: (0, 0),
        };
        match formula::decode(&n.rgce, &[], &ctx) {
            Ok(text) => out.push(NameOut {
                name: n.name.clone(),
                local_sheet: (n.sheet > 0).then(|| n.sheet as u32 - 1),
                hidden: n.hidden,
                formula: text,
            }),
            Err(token) => report.unsupported.push(Unsupported {
                sheet: String::new(),
                cell: format!("name:{}", n.name),
                token,
            }),
        }
    }
    out
}

/// Colour indexes 8..64 of the default BIFF8 palette.
pub const DEFAULT_PALETTE: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

impl Book {
    /// RGB of a colour index, or `None` for automatic/system colours.
    pub fn rgb(&self, icv: u16) -> Option<u32> {
        match icv {
            0..=7 => Some(
                [
                    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
                ][icv as usize],
            ),
            8..=63 => self.palette.get(icv as usize - 8).copied(),
            // 64 and 65 are the system colours; past them only the RGB colours a converter
            // appended to the palette (the BIFF8 reader keeps 56 entries).
            66..=0x7FFE => self.palette.get(icv as usize - 8).copied(),
            _ => None,
        }
    }

    /// Index into the FONT list of an XF/run font index (BIFF skips index 4).
    pub fn font_slot(ifnt: u16) -> usize {
        if ifnt >= 4 {
            ifnt as usize - 1
        } else {
            ifnt as usize
        }
    }
}
