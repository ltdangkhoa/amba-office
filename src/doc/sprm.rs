//! Single property modifiers ([MS-DOC] 2.2.5 `Sprm`, 2.6 the sprm tables) and the
//! character, paragraph, table and section properties they build. A `grpprl` is read until
//! its bytes run out; a sprm whose operand is truncated ends the loop.

use super::frame::{Frame, TblPos};
use super::plc::{i16_at, i32_at, u16_at, u32_at, u8_at};

pub(super) struct Sprm<'a> {
    pub op: u16,
    pub arg: &'a [u8],
}

/// The sprms of a `grpprl`, bounded by its length.
pub(super) fn iter(grpprl: &[u8]) -> impl Iterator<Item = Sprm<'_>> {
    let mut o = 0usize;
    std::iter::from_fn(move || {
        let op = u16_at(grpprl, o)?;
        let rest = grpprl.get(o + 2..)?;
        let (skip, len) = operand_len(op, rest)?;
        let arg = rest.get(skip..skip.checked_add(len)?)?;
        o += 2 + skip + len;
        Some(Sprm { op, arg })
    })
}

/// (bytes before the operand, operand length) from the sprm's `spra` bits.
pub(super) fn operand_len(op: u16, rest: &[u8]) -> Option<(usize, usize)> {
    Some(match op >> 13 {
        0 | 1 => (0, 1),
        2 | 4 | 5 => (0, 2),
        3 => (0, 4),
        7 => (0, 3),
        _ => match op {
            // sprmTDefTable: a two-byte size, one more than the operand.
            0xD608 => (2, (u16_at(rest, 0)? as usize).saturating_sub(1)),
            // sprmPChgTabs: size 255 means "compute from the content".
            0xC615 if u8_at(rest, 0)? == 255 => {
                let del = u8_at(rest, 1)? as usize;
                let add = u8_at(rest, 2 + del * 4)? as usize;
                (1, 1 + del * 4 + 1 + add * 3)
            }
            _ => (1, u8_at(rest, 0)? as usize),
        },
    })
}

/// An RGB colour as `RRGGBB`, or `auto`.
pub(super) type Color = String;

/// The 16 `Ico` colours ([MS-DOC] 2.9.119).
pub(super) fn ico(i: u8) -> Option<Color> {
    const T: [&str; 17] = [
        "auto", "000000", "0000FF", "00FFFF", "00FF00", "FF00FF", "FF0000", "FFFF00", "FFFFFF",
        "000080", "008080", "008000", "800080", "800000", "808000", "808080", "C0C0C0",
    ];
    T.get(i as usize).map(|s| s.to_string())
}

/// A `COLORREF` (r, g, b, fAuto).
pub(super) fn colorref(b: &[u8]) -> Option<Color> {
    let v = u32_at(b, 0)?;
    if v >> 24 == 0xFF {
        return Some("auto".into());
    }
    Some(format!(
        "{:02X}{:02X}{:02X}",
        v & 0xFF,
        (v >> 8) & 0xFF,
        (v >> 16) & 0xFF
    ))
}

/// A border: line width in eighths of a point, type, colour, spacing in points.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Brc {
    pub width: u8,
    pub kind: u8,
    pub color: Color,
    pub space: u8,
}

impl Brc {
    /// `Brc80` (4 bytes); `None` for the nil border 0xFFFFFFFF.
    pub fn from80(b: &[u8]) -> Option<Brc> {
        if u32_at(b, 0)? == 0xFFFF_FFFF {
            return None;
        }
        Some(Brc {
            width: b[0],
            kind: b[1],
            color: ico(b[2]).unwrap_or_else(|| "auto".into()),
            space: b[3] & 0x1F,
        })
    }

    /// `Brc` (8 bytes).
    pub fn from97(b: &[u8]) -> Option<Brc> {
        if b.len() < 8 || u32_at(b, 4)? == 0xFFFF_FFFF {
            return None;
        }
        Some(Brc {
            width: b[4],
            kind: b[5],
            color: colorref(b)?,
            space: b[6] & 0x1F,
        })
    }
}

/// Shading: fill colour (solid patterns use the foreground colour).
pub(super) fn shd80(v: u16) -> Option<Color> {
    let (fore, back, ipat) = ((v & 0x1F) as u8, ((v >> 5) & 0x1F) as u8, v >> 10);
    match ipat {
        0 if back != 0 => ico(back),
        1 => ico(fore),
        _ => None,
    }
}

/// `Shd` (10 bytes).
pub(super) fn shd(b: &[u8]) -> Option<Color> {
    let ipat = u16_at(b, 8)?;
    let c = if ipat == 1 {
        colorref(b)?
    } else {
        colorref(b.get(4..)?)?
    };
    (c != "auto" && (ipat == 0 || ipat == 1)).then_some(c)
}

/// Character properties set by sprms (unset fields come from the styles).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Chp {
    pub istd: Option<u16>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: Option<bool>,
    pub dstrike: Option<bool>,
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    pub vanish: Option<bool>,
    pub outline: Option<bool>,
    pub shadow: Option<bool>,
    pub underline: Option<u8>,
    pub color: Option<Color>,
    pub size: Option<u16>,
    pub font_ascii: Option<u16>,
    pub font_ea: Option<u16>,
    pub font_cs: Option<u16>,
    pub highlight: Option<u8>,
    /// 1 superscript, 2 subscript.
    pub vert: Option<u8>,
    pub spacing: Option<i16>,
    pub shading: Option<Color>,
    /// Revision marks: inserted or deleted text, with the author (`SttbfRMark` index) and
    /// the date (`DTTM`) of each.
    pub ins: bool,
    pub del: bool,
    pub ins_by: Option<(u16, u32)>,
    pub del_by: Option<(u16, u32)>,
    /// `sprmCFSpec`: the character is a special one (note reference, picture, ...).
    pub spec: bool,
    /// `sprmCPicLocation`: where the picture of a 0x01 character is in the data stream.
    pub pic: Option<u32>,
}

/// A toggle operand: 0 off, 1 on, 0x80 as the style, 0x81 the opposite of the style.
fn toggle(arg: &[u8], base: Option<bool>) -> Option<bool> {
    match arg.first()? {
        0 => Some(false),
        1 => Some(true),
        0x80 => base,
        0x81 => Some(!base.unwrap_or(false)),
        _ => None,
    }
}

impl Chp {
    /// Applies the character sprms of `grpprl`; toggles resolve against `base` (the
    /// properties the styles give).
    pub fn apply(&mut self, grpprl: &[u8], base: &Chp) {
        for s in iter(grpprl) {
            let a = s.arg;
            match s.op {
                0x0835 => self.bold = toggle(a, base.bold),
                0x0836 => self.italic = toggle(a, base.italic),
                0x0837 => self.strike = toggle(a, base.strike),
                0x0838 => self.outline = toggle(a, base.outline),
                0x0839 => self.shadow = toggle(a, base.shadow),
                0x083A => self.small_caps = toggle(a, base.small_caps),
                0x083B => self.caps = toggle(a, base.caps),
                0x083C => self.vanish = toggle(a, base.vanish),
                0x2A53 => self.dstrike = toggle(a, base.dstrike),
                0x2A3E => self.underline = u8_at(a, 0),
                0x2A42 => self.color = u8_at(a, 0).and_then(ico),
                0x6870 => self.color = colorref(a),
                0x4A43 => self.size = u16_at(a, 0),
                0x2A48 => self.vert = u8_at(a, 0),
                0x4A4F => self.font_ascii = u16_at(a, 0),
                0x4A50 => self.font_ea = u16_at(a, 0),
                0x4A51 => self.font_cs = u16_at(a, 0),
                0x2A0C => self.highlight = u8_at(a, 0),
                0x8840 => self.spacing = i16_at(a, 0),
                0x4A30 => self.istd = u16_at(a, 0),
                0x4866 => self.shading = u16_at(a, 0).and_then(shd80),
                0xCA71 => self.shading = shd(a),
                0x0801 => self.ins = a.first() == Some(&1),
                0x0800 => self.del = a.first() == Some(&1),
                0x4804 => {
                    self.ins_by = Some((u16_at(a, 0).unwrap_or(0), self.ins_by.map_or(0, |b| b.1)))
                }
                0x6805 => {
                    self.ins_by = Some((self.ins_by.map_or(0, |b| b.0), u32_at(a, 0).unwrap_or(0)))
                }
                0x4863 => {
                    self.del_by = Some((u16_at(a, 0).unwrap_or(0), self.del_by.map_or(0, |b| b.1)))
                }
                0x6864 => {
                    self.del_by = Some((self.del_by.map_or(0, |b| b.0), u32_at(a, 0).unwrap_or(0)))
                }
                0x0855 => self.spec = a.first() == Some(&1),
                0x6A03 => self.pic = u32_at(a, 0),
                // sprmCPlain: back to the paragraph style's properties; it keeps the style, revision marks and special flags.
                0x2A33 => {
                    *self = Chp {
                        istd: self.istd,
                        ins: self.ins,
                        del: self.del,
                        ins_by: self.ins_by,
                        del_by: self.del_by,
                        spec: self.spec,
                        pic: self.pic,
                        ..Chp::default()
                    }
                }
                _ => {}
            }
        }
    }

    /// `self` with every field `over` sets replaced.
    pub fn merged(&self, over: &Chp) -> Chp {
        macro_rules! pick { ($($f:ident),*) => { Chp { $($f: over.$f.clone().or_else(|| self.$f.clone()),)* ins: over.ins || self.ins, del: over.del || self.del, spec: over.spec || self.spec } } }
        pick!(
            istd, bold, italic, strike, dstrike, caps, small_caps, vanish, outline, shadow,
            underline, color, size, font_ascii, font_ea, font_cs, highlight, vert, spacing,
            shading, ins_by, del_by, pic
        )
    }
}

/// A tab stop; `kind` 0 left, 1 centre, 2 right, 3 decimal, 4 bar, 255 cleared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tab {
    pub pos: i16,
    pub kind: u8,
    pub leader: u8,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Pap {
    pub jc: Option<u8>,
    pub keep: Option<bool>,
    pub keep_next: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow: Option<bool>,
    pub ind_left: Option<i16>,
    pub ind_right: Option<i16>,
    pub ind_first: Option<i16>,
    pub before: Option<u16>,
    pub after: Option<u16>,
    /// Automatic space before and after (`sprmPFDyaBeforeAuto`, `sprmPFDyaAfterAuto`).
    pub before_auto: Option<bool>,
    pub after_auto: Option<bool>,
    /// No space between paragraphs of the same style (`sprmPFContextualSpacing`).
    pub contextual: Option<bool>,
    /// (dyaLine, fMultLinespace).
    pub line: Option<(i16, i16)>,
    pub tabs: Vec<Tab>,
    pub ilvl: Option<u8>,
    pub ilfo: Option<u16>,
    pub outline: Option<u8>,
    pub shading: Option<Color>,
    pub in_table: bool,
    pub ttp: bool,
    pub itap: i32,
    pub inner_cell: bool,
    pub inner_ttp: bool,
    pub tap: Tap,
    pub frame: Frame,
}

impl Pap {
    pub fn apply(&mut self, grpprl: &[u8]) {
        for s in iter(grpprl) {
            let a = s.arg;
            let flag = || a.first().map(|b| *b != 0);
            if self.frame.apply(s.op, a) {
                continue;
            }
            match s.op {
                0x2403 | 0x2461 => self.jc = u8_at(a, 0),
                0x2405 => self.keep = flag(),
                0x2406 => self.keep_next = flag(),
                0x2407 => self.page_break_before = flag(),
                0x2431 => self.widow = flag(),
                0x840F | 0x845E => self.ind_left = i16_at(a, 0),
                0x840E | 0x845D => self.ind_right = i16_at(a, 0),
                0x8411 | 0x8460 => self.ind_first = i16_at(a, 0),
                0xA413 => self.before = u16_at(a, 0),
                0xA414 => self.after = u16_at(a, 0),
                0x245B => self.before_auto = flag(),
                0x245C => self.after_auto = flag(),
                0x246D => self.contextual = flag(),
                0x6412 => {
                    self.line = Some((i16_at(a, 0).unwrap_or(240), i16_at(a, 2).unwrap_or(1)))
                }
                0x260A => self.ilvl = u8_at(a, 0),
                0x460B => self.ilfo = u16_at(a, 0),
                0x2640 => self.outline = u8_at(a, 0),
                0x442D => self.shading = u16_at(a, 0).and_then(shd80),
                0xC64D => self.shading = shd(a),
                0x2416 => self.in_table = flag().unwrap_or(false),
                0x2417 => self.ttp = flag().unwrap_or(false),
                0x6649 => self.itap = i32_at(a, 0).unwrap_or(0),
                0x244B => self.inner_cell = flag().unwrap_or(false),
                0x244C => self.inner_ttp = flag().unwrap_or(false),
                0xC60D => self.change_tabs(a, false),
                0xC615 => self.change_tabs(a, true),
                op if op >> 10 & 7 == 5 => self.tap.apply(op, a),
                _ => {}
            }
        }
    }

    /// `PChgTabsPapx` / `PChgTabs`: deleted positions (with a tolerance in the second form),
    /// then added stops.
    fn change_tabs(&mut self, a: &[u8], tolerance: bool) {
        let del = u8_at(a, 0).unwrap_or(0) as usize;
        let mut o = 1;
        for i in 0..del {
            let Some(pos) = i16_at(a, o + i * 2) else {
                return;
            };
            self.tabs.retain(|t| t.pos != pos);
            self.tabs.push(Tab {
                pos,
                kind: 255,
                leader: 0,
            });
        }
        o += del * if tolerance { 4 } else { 2 };
        let add = u8_at(a, o).unwrap_or(0) as usize;
        o += 1;
        for i in 0..add {
            let (Some(pos), Some(tbd)) = (i16_at(a, o + i * 2), u8_at(a, o + add * 2 + i)) else {
                return;
            };
            self.tabs.retain(|t| t.pos != pos);
            self.tabs.push(Tab {
                pos,
                kind: tbd & 7,
                leader: (tbd >> 3) & 7,
            });
        }
        self.tabs.sort_by_key(|t| t.pos);
    }
}

/// One table cell of a row (`TC80` and the cell sprms).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Tc {
    pub first_merged: bool,
    pub merged: bool,
    pub vert_merge: bool,
    pub vert_restart: bool,
    /// 0 top, 1 centre, 2 bottom.
    pub valign: u8,
    /// top, left, bottom, right.
    pub borders: [Option<Brc>; 4],
    pub shading: Option<Color>,
    /// Cell padding in twips (`sprmTCellPadding`): top, left, bottom, right.
    pub padding: [Option<u16>; 4],
}

/// Row properties, carried by the row-end paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Tap {
    /// Cell boundaries, `cells + 1` positions in twips.
    pub centers: Vec<i16>,
    pub cells: Vec<Tc>,
    pub jc: Option<u16>,
    pub left: i16,
    pub gap_half: i16,
    pub height: Option<i16>,
    /// The row may not break across pages (`sprmTFCantSplit`, `sprmTFCantSplit90`).
    pub cant_split: bool,
    /// The row repeats at the top of each page (`sprmTTableHeader`).
    pub header: bool,
    /// top, left, bottom, right, insideH, insideV.
    pub borders: [Option<Brc>; 6],
    pub pos: TblPos,
    /// Default cell padding in twips (`sprmTCellPaddingDefault`): top, left, bottom, right.
    pub padding: [Option<u16>; 4],
}

impl Tap {
    fn apply(&mut self, op: u16, a: &[u8]) {
        match op {
            0xD608 => self.def_table(a),
            0x5400 | 0x548A => self.jc = u16_at(a, 0),
            0x9601 => self.left = i16_at(a, 0).unwrap_or(0),
            0x9602 => self.gap_half = i16_at(a, 0).unwrap_or(0),
            0x9407 => self.height = i16_at(a, 0),
            0x3403 | 0x3466 => self.cant_split = a.first().is_some_and(|b| *b != 0),
            0x3404 => self.header = a.first().is_some_and(|b| *b != 0),
            0xD605 => {
                for (i, b) in self.borders.iter_mut().enumerate() {
                    *b = a.get(i * 4..4 + i * 4).and_then(Brc::from80);
                }
            }
            0xD613 => {
                for (i, b) in self.borders.iter_mut().enumerate() {
                    *b = a.get(i * 8..8 + i * 8).and_then(Brc::from97);
                }
            }
            0xD609 => {
                for (i, c) in self.cells.iter_mut().enumerate() {
                    c.shading = u16_at(a, i * 2).and_then(shd80);
                }
            }
            0xD612 => {
                for (i, c) in self.cells.iter_mut().enumerate() {
                    c.shading = a.get(i * 10..10 + i * 10).and_then(shd);
                }
            }
            0xD62B => {
                // sprmTVertMerge: itc, then 0 none, 1 continue, 3 restart.
                if let (Some(itc), Some(v)) = (u8_at(a, 0), u8_at(a, 1)) {
                    if let Some(c) = self.cells.get_mut(itc as usize) {
                        c.vert_merge = v != 0;
                        c.vert_restart = v == 3;
                    }
                }
            }
            0xD632 => {
                if let Some((first, lim, sides, w)) = cssa(a) {
                    let end = lim.min(self.cells.len());
                    for c in self.cells.get_mut(first.min(end)..end).unwrap_or_default() {
                        set_sides(&mut c.padding, sides, w);
                    }
                }
            }
            0xD634 => {
                if let Some((_, _, sides, w)) = cssa(a) {
                    set_sides(&mut self.padding, sides, w);
                }
            }
            _ => {
                self.pos.apply(op, a);
            }
        }
    }

    /// The padding of cell `i` on one side (0 top, 1 left, 2 bottom, 3 right), in twips:
    /// the cell's own, then the table default; left and right fall back to `dxaGapHalf`.
    pub fn cell_padding(&self, i: usize, side: usize) -> Option<i32> {
        let own = self.cells.get(i).and_then(|c| c.padding[side]);
        let gap = (side % 2 == 1).then_some(self.gap_half.max(0) as i32);
        own.or(self.padding[side]).map(i32::from).or(gap)
    }

    /// `TDefTableOperand`: itcMac, the boundaries, then up to itcMac `TC80`s.
    fn def_table(&mut self, a: &[u8]) {
        let n = u8_at(a, 0).unwrap_or(0) as usize;
        self.centers = (0..=n).map_while(|i| i16_at(a, 1 + i * 2)).collect();
        let n = self.centers.len().saturating_sub(1);
        self.centers.truncate(n + 1);
        let tc_at = 1 + (n + 1) * 2;
        self.cells = (0..n)
            .map(|i| {
                let Some(tc) = a.get(tc_at + i * 20..tc_at + i * 20 + 20) else {
                    return Tc::default();
                };
                let f = u16_at(tc, 0).unwrap_or(0);
                Tc {
                    first_merged: f & 1 != 0,
                    merged: f & 2 != 0,
                    vert_merge: f & 0x20 != 0,
                    vert_restart: f & 0x40 != 0,
                    valign: ((f >> 7) & 3) as u8,
                    borders: [4usize, 8, 12, 16].map(|o| tc.get(o..o + 4).and_then(Brc::from80)),
                    shading: None,
                    padding: [None; 4],
                }
            })
            .collect();
    }
}

/// A `CSSA` operand: first cell, cell limit, side bits (top, left, bottom, right) and a width in
/// twips (only `ftsDxa` and `ftsNil` widths are meaningful for padding).
fn cssa(a: &[u8]) -> Option<(usize, usize, u8, u16)> {
    let (first, lim, sides, fts) = (u8_at(a, 0)?, u8_at(a, 1)?, u8_at(a, 2)?, u8_at(a, 3)?);
    let w = match fts {
        0 | 1 => 0,
        3 => u16_at(a, 4)?,
        _ => return None,
    };
    Some((first as usize, lim as usize, sides, w))
}

fn set_sides(padding: &mut [Option<u16>; 4], sides: u8, w: u16) {
    for (i, p) in padding.iter_mut().enumerate() {
        if sides & (1 << i) != 0 {
            *p = Some(w);
        }
    }
}

/// Section properties.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sep {
    pub width: u16,
    pub height: u16,
    pub left: u16,
    pub right: u16,
    pub top: i16,
    pub bottom: i16,
    pub header: u16,
    pub footer: u16,
    pub gutter: u16,
    pub landscape: bool,
    pub columns: u16,
    pub column_space: u16,
    /// 0 continuous, 1 new column, 2 new page, 3 even page, 4 odd page.
    pub break_kind: u8,
    pub title_page: bool,
    /// Page borders: top, left, bottom, right.
    pub page_borders: [Option<Brc>; 4],
    /// `PGBProp` (`sprmSPgbProp`): which pages (bits 0-2) and the offset origin (bits 5-7).
    pub page_border_prop: u16,
    /// Page number format (`sprmSNfcPgn`): 0 decimal, 1/2 upper/lower Roman, 3/4 letters.
    pub page_nfc: u8,
    /// Page numbers restart at `page_start` (`sprmSFPgnRestart`, `sprmSPgnStart97`).
    pub page_restart: bool,
    pub page_start: u16,
}

impl Default for Sep {
    fn default() -> Self {
        Sep {
            width: 12240,
            height: 15840,
            left: 1800,
            right: 1800,
            top: 1440,
            bottom: 1440,
            header: 720,
            footer: 720,
            gutter: 0,
            landscape: false,
            columns: 1,
            column_space: 720,
            break_kind: 2,
            title_page: false,
            page_borders: [None, None, None, None],
            page_border_prop: 0,
            page_nfc: 0,
            page_restart: false,
            page_start: 1,
        }
    }
}

impl Sep {
    pub fn apply(&mut self, grpprl: &[u8]) {
        for s in iter(grpprl) {
            let a = s.arg;
            let u = || u16_at(a, 0);
            match s.op {
                0xB01F => self.width = u().unwrap_or(self.width),
                0xB020 => self.height = u().unwrap_or(self.height),
                0xB021 => self.left = u().unwrap_or(self.left),
                0xB022 => self.right = u().unwrap_or(self.right),
                0x9023 => self.top = i16_at(a, 0).unwrap_or(self.top),
                0x9024 => self.bottom = i16_at(a, 0).unwrap_or(self.bottom),
                0xB017 => self.header = u().unwrap_or(self.header),
                0xB018 => self.footer = u().unwrap_or(self.footer),
                0xB025 => self.gutter = u().unwrap_or(0),
                0x301D => self.landscape = u8_at(a, 0) == Some(2),
                0x500B => self.columns = u().unwrap_or(0).saturating_add(1).min(45),
                0x900C => self.column_space = u().unwrap_or(self.column_space),
                0x3009 => self.break_kind = u8_at(a, 0).unwrap_or(2),
                0x300A => self.title_page = u8_at(a, 0) == Some(1),
                0x522F => self.page_border_prop = u().unwrap_or(0),
                0x300E => self.page_nfc = u8_at(a, 0).unwrap_or(0),
                0x3011 => self.page_restart = u8_at(a, 0).is_some_and(|v| v != 0),
                0x501C => self.page_start = u().unwrap_or(1),
                0x702B..=0x702E => {
                    self.page_borders[usize::from(s.op - 0x702B)] = Brc::from80(a);
                }
                0xD234..=0xD237 => {
                    self.page_borders[usize::from(s.op - 0xD234)] = Brc::from97(a);
                }
                _ => {}
            }
        }
    }
}
