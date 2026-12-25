//! Text atoms and their styles ([MS-PPT] 2.9: TextHeaderAtom, TextCharsAtom, TextBytesAtom,
//! StyleTextPropAtom, TxMasterStyleAtom, TxInteractiveInfoAtom).

use super::persist::rt;
use crate::odraw::records::Record;
use crate::odraw::{u16_at, u32_at};

/// Paragraph properties; `None` is "not set here" (inherited).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Pf {
    pub bullet: Option<bool>,
    pub bullet_char: Option<char>,
    pub bullet_font: Option<u16>,
    pub bullet_color: Option<u32>,
    pub bullet_size: Option<i16>,
    pub align: Option<u16>,
    pub line_spacing: Option<i16>,
    pub space_before: Option<i16>,
    pub space_after: Option<i16>,
    pub left_margin: Option<u16>,
    pub indent: Option<u16>,
}

/// Character properties; `None` is "not set here".
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Cf {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub font: Option<u16>,
    pub size: Option<u16>,
    /// A `ColorIndexStruct`: red, green, blue, index (0xFE: the RGB, 0..7: scheme colour).
    pub color: Option<u32>,
}

macro_rules! overlay {
    ($base:expr, $over:expr, $($f:ident),*) => {{
        let mut out = $base.clone();
        $( if $over.$f.is_some() { out.$f = $over.$f.clone(); } )*
        out
    }};
}

impl Pf {
    /// `self` with every field `over` sets replaced.
    pub fn overlay(&self, over: &Pf) -> Pf {
        overlay!(
            self,
            over,
            bullet,
            bullet_char,
            bullet_font,
            bullet_color,
            bullet_size,
            align,
            line_spacing,
            space_before,
            space_after,
            left_margin,
            indent
        )
    }
}

impl Cf {
    /// `self` with every field `over` sets replaced.
    pub fn overlay(&self, over: &Cf) -> Cf {
        overlay!(self, over, bold, italic, underline, font, size, color)
    }
}

/// A cursor over a byte slice that never reads out of range.
struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cur<'_> {
    fn u16(&mut self) -> Option<u16> {
        let v = self.b.get(self.at..self.at + 2)?;
        self.at += 2;
        Some(u16::from_le_bytes([v[0], v[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        let v = self.b.get(self.at..self.at + 4)?;
        self.at += 4;
        Some(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    }
}

/// A `TextPFException`.
fn read_pf(c: &mut Cur<'_>) -> Option<Pf> {
    let m = c.u32()?;
    let mut pf = Pf::default();
    if m & 0xF != 0 {
        let flags = c.u16()?;
        if m & 1 != 0 {
            pf.bullet = Some(flags & 1 != 0);
        }
    }
    if m & 0x80 != 0 {
        pf.bullet_char = char::from_u32(c.u16()? as u32).filter(|&ch| ch != '\0');
    }
    if m & 0x10 != 0 {
        pf.bullet_font = Some(c.u16()?);
    }
    if m & 0x40 != 0 {
        pf.bullet_size = Some(c.u16()? as i16);
    }
    if m & 0x20 != 0 {
        pf.bullet_color = Some(c.u32()?);
    }
    if m & 0x800 != 0 {
        pf.align = Some(c.u16()?);
    }
    if m & 0x1000 != 0 {
        pf.line_spacing = Some(c.u16()? as i16);
    }
    if m & 0x2000 != 0 {
        pf.space_before = Some(c.u16()? as i16);
    }
    if m & 0x4000 != 0 {
        pf.space_after = Some(c.u16()? as i16);
    }
    if m & 0x100 != 0 {
        pf.left_margin = Some(c.u16()?);
    }
    if m & 0x400 != 0 {
        pf.indent = Some(c.u16()?);
    }
    if m & 0x8000 != 0 {
        c.u16()?;
    }
    if m & 0x10_0000 != 0 {
        let n = c.u16()? as usize;
        c.at = c.at.checked_add(n.checked_mul(4)?)?;
    }
    if m & 0x1_0000 != 0 {
        c.u16()?;
    }
    if m & 0xE_0000 != 0 {
        c.u16()?;
    }
    if m & 0x20_0000 != 0 {
        c.u16()?;
    }
    Some(pf)
}

/// A `TextCFException`.
fn read_cf(c: &mut Cur<'_>) -> Option<Cf> {
    let m = c.u32()?;
    let mut cf = Cf::default();
    if m & 0x3EB7 != 0 {
        let style = c.u16()?;
        let bit = |mask: u32, b: u16| (m & mask != 0).then_some(style & b != 0);
        cf.bold = bit(1, 1);
        cf.italic = bit(2, 2);
        cf.underline = bit(4, 4);
    }
    if m & 0x1_0000 != 0 {
        cf.font = Some(c.u16()?);
    }
    for mask in [0x20_0000, 0x40_0000, 0x80_0000] {
        if m & mask != 0 {
            c.u16()?;
        }
    }
    if m & 0x2_0000 != 0 {
        cf.size = Some(c.u16()?);
    }
    if m & 0x4_0000 != 0 {
        cf.color = Some(c.u32()?);
    }
    if m & 0x8_0000 != 0 {
        c.u16()?;
    }
    Some(cf)
}

/// A run of `len` characters with the same properties.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Span<T> {
    pub len: usize,
    pub level: u16,
    pub props: T,
    /// The exception's bytes as stored (mask first), so a writer keeps what `props` omits.
    pub raw: Vec<u8>,
}

/// One text block (a text box's or placeholder's text): its type, characters, runs and
/// hyperlink ranges.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TextBlock {
    /// `TextHeaderAtom.textType`: 0 title, 1 body, 2 notes, 4 other, 5 centre body,
    /// 6 centre title, 7 half body, 8 quarter body.
    pub text_type: u32,
    pub text: Vec<u16>,
    pub paras: Vec<Span<Pf>>,
    pub chars: Vec<Span<Cf>>,
    /// Character ranges with their `ExHyperlink` id.
    pub links: Vec<(usize, usize, u32)>,
}

/// Reads the text blocks of a record list (a `ClientTextbox`'s children, or the records
/// after one `SlidePersistAtom` of a `SlideListWithText`). Each `TextHeaderAtom` starts a
/// block.
pub(crate) fn blocks(records: &[Record<'_>]) -> Vec<TextBlock> {
    let mut out: Vec<TextBlock> = Vec::new();
    let mut pending_link: Option<u32> = None;
    for r in records {
        let b = r.body();
        match r.rec_type {
            rt::TEXT_HEADER => out.push(TextBlock {
                text_type: u32_at(b, 0),
                ..TextBlock::default()
            }),
            rt::TEXT_CHARS => {
                if let Some(t) = out.last_mut() {
                    t.text = crate::odraw::utf16_units(b);
                }
            }
            rt::TEXT_BYTES => {
                if let Some(t) = out.last_mut() {
                    t.text = b.iter().map(|&c| c as u16).collect();
                }
            }
            rt::STYLE_TEXT_PROP => {
                if let Some(t) = out.last_mut() {
                    read_style(b, t);
                }
            }
            rt::INTERACTIVE_INFO => pending_link = link_id(r),
            rt::TX_INTERACTIVE_INFO => {
                if let (Some(t), Some(id)) = (out.last_mut(), pending_link.take()) {
                    t.links
                        .push((u32_at(b, 0) as usize, u32_at(b, 4) as usize, id));
                }
            }
            _ => {}
        }
    }
    out
}

/// The `ExHyperlink` id of an `InteractiveInfo` container whose action is a hyperlink.
pub(crate) fn link_id(r: &Record<'_>) -> Option<u32> {
    let a = r.child(rt::INTERACTIVE_INFO_ATOM)?.body();
    // action 4 = hyperlink; `exHyperlinkIdRef` at 4.
    (a.get(8) == Some(&4)).then(|| u32_at(a, 4))
}

/// `StyleTextPropAtom`: paragraph runs then character runs, each covering the text plus one.
fn read_style(b: &[u8], t: &mut TextBlock) {
    let total = t.text.len() + 1;
    let mut c = Cur { b, at: 0 };
    let mut covered = 0;
    while covered < total {
        let Some(len) = c.u32() else { return };
        let Some(level) = c.u16() else { return };
        let from = c.at;
        let Some(pf) = read_pf(&mut c) else { return };
        let raw = b.get(from..c.at).unwrap_or_default().to_vec();
        let len = (len as usize).clamp(1, total - covered);
        covered += len;
        t.paras.push(Span {
            len,
            level: level.min(4),
            props: pf,
            raw,
        });
    }
    covered = 0;
    while covered < total {
        let Some(len) = c.u32() else { return };
        let from = c.at;
        let Some(cf) = read_cf(&mut c) else { return };
        let raw = b.get(from..c.at).unwrap_or_default().to_vec();
        let len = (len as usize).clamp(1, total - covered);
        covered += len;
        t.chars.push(Span {
            len,
            level: 0,
            props: cf,
            raw,
        });
    }
}

/// The five levels of a `TxMasterStyleAtom` (or fewer when the record has fewer).
pub(crate) fn master_levels(r: &Record<'_>) -> Vec<(Pf, Cf)> {
    let b = r.body();
    let mut c = Cur { b, at: 0 };
    let n = c.u16().unwrap_or(0).min(5);
    let mut out = Vec::new();
    for _ in 0..n {
        if r.instance >= 5 && c.u16().is_none() {
            break;
        }
        let (Some(pf), Some(cf)) = (read_pf(&mut c), read_cf(&mut c)) else {
            break;
        };
        out.push((pf, cf));
    }
    out
}

/// One paragraph of a block, cut into runs: `(level, paragraph props, [(text, char props,
/// link id)])`. Vertical tab is a line break and is returned as `\u{b}` inside the text.
pub(crate) type Paragraph = (u16, Pf, Vec<(String, Cf, Option<u32>)>);

/// Splits a block into paragraphs at carriage returns, with each run's properties.
pub(crate) fn paragraphs(t: &TextBlock) -> Vec<Paragraph> {
    let n = t.text.len();
    let pf_at = spans_index(&t.paras, n + 1);
    let cf_at = spans_index(&t.chars, n + 1);
    let link_at = links_index(&t.links, n);
    let mut out: Vec<Paragraph> = Vec::new();
    let mut start = 0;
    for end in (0..=n).filter(|&i| i == n || t.text[i] == 0x0D) {
        let (level, pf) = pf_at[start]
            .map(|k| (t.paras[k].level, t.paras[k].props.clone()))
            .unwrap_or_default();
        let mut runs: Vec<(String, Cf, Option<u32>)> = Vec::new();
        let mut i = start;
        while i < end {
            let key = (cf_at[i], link_at[i]);
            let mut j = i;
            while j < end && (cf_at[j], link_at[j]) == key {
                j += 1;
            }
            let text = String::from_utf16_lossy(&t.text[i..j]);
            let cf = key.0.map(|k| t.chars[k].props.clone()).unwrap_or_default();
            runs.push((text, cf, key.1));
            i = j;
        }
        if runs.is_empty() {
            // An empty paragraph keeps its size through its end-of-paragraph properties.
            let cf = cf_at[end.min(n)]
                .map(|k| t.chars[k].props.clone())
                .unwrap_or_default();
            runs.push((String::new(), cf, None));
        }
        out.push((level, pf, runs));
        start = end + 1;
    }
    out
}

/// For each of `n` characters, the id of the first link covering it.
pub(super) fn links_index(links: &[(usize, usize, u32)], n: usize) -> Vec<Option<u32>> {
    let mut out = vec![None; n];
    // The next character without a link, at or after each; shortened on the way.
    let mut free: Vec<usize> = (0..=n).collect();
    for &(start, end, id) in links {
        let mut at = start.min(n);
        while at < end.min(n) {
            if free[at] == at {
                out[at] = Some(id);
                free[at] = at + 1;
            }
            let next = free[at];
            free[at] = free[next];
            at = next;
        }
    }
    out
}

/// For each character position, the index of the span covering it.
fn spans_index<T>(spans: &[Span<T>], n: usize) -> Vec<Option<usize>> {
    let mut out = vec![None; n + 1];
    let mut at = 0;
    for (k, s) in spans.iter().enumerate() {
        for slot in out.iter_mut().skip(at).take(s.len) {
            *slot = Some(k);
        }
        at += s.len;
    }
    // Text past the last run keeps the last run's properties.
    let last = spans.len().checked_sub(1);
    for slot in out.iter_mut().skip(at) {
        *slot = last;
    }
    out
}

/// The 8 colours of a `ColorSchemeAtom`.
pub(crate) fn scheme(r: &Record<'_>) -> [[u8; 3]; 8] {
    let b = r.body();
    let mut out = [[0u8; 3]; 8];
    for (i, c) in out.iter_mut().enumerate() {
        let v = u32_at(b, i * 4).to_le_bytes();
        *c = [v[0], v[1], v[2]];
    }
    out
}

/// A font name of a `FontEntityAtom` (`lfFaceName`, 32 UTF-16 units).
pub(crate) fn font_name(r: &Record<'_>) -> String {
    let b = r.body();
    let units: Vec<u16> = (0..32)
        .map(|i| u16_at(b, i * 2))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub(crate) fn read_pf_for_tests(b: &[u8]) -> Pf {
    read_pf(&mut Cur { b, at: 0 }).unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn read_cf_for_tests(b: &[u8]) -> Cf {
    read_cf(&mut Cur { b, at: 0 }).unwrap_or_default()
}
