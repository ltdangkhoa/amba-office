//! The style sheet ([MS-DOC] 2.9.271 `STSH`) and the font table (2.9.284 `SttbfFfn`).

use super::plc::{u16_at, u8_at};
use super::sprm::{Chp, Pap};

/// Style kinds (`stk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Para,
    Char,
    Table,
    List,
}

#[derive(Debug, Clone)]
pub(super) struct Style {
    pub istd: u16,
    pub sti: u16,
    pub kind: Kind,
    pub name: String,
    pub base: Option<u16>,
    pub next: Option<u16>,
    /// The style's own sprms (not inherited).
    pub papx: Vec<u8>,
    pub chpx: Vec<u8>,
}

pub(super) struct Stsh {
    /// Indexed by istd; empty slots are `None`.
    pub styles: Vec<Option<Style>>,
    /// Default fonts (`rgftcStandardChpStsh`): ascii, East Asian, other.
    pub default_fonts: [u16; 3],
}

const NIL: u16 = 0x0FFF;
/// Deeper `basedOn` chains are cut (a cycle or a hostile file).
const MAX_DEPTH: usize = 64;

impl Stsh {
    pub fn parse(table: &[u8], fc: u32, lcb: u32) -> Stsh {
        let mut out = Stsh {
            styles: Vec::new(),
            default_fonts: [0; 3],
        };
        let Some(b) = (fc as usize)
            .checked_add(lcb as usize)
            .and_then(|end| table.get(fc as usize..end))
        else {
            return out;
        };
        let Some(cb_stshi) = u16_at(b, 0) else {
            return out;
        };
        let stshi = b.get(2..2 + cb_stshi as usize).unwrap_or(&[]);
        let cstd = u16_at(stshi, 0).unwrap_or(0) as usize;
        let cb_base = u16_at(stshi, 2).unwrap_or(10) as usize;
        for (i, f) in out.default_fonts.iter_mut().enumerate() {
            *f = u16_at(stshi, 12 + i * 2).unwrap_or(0);
        }
        let mut o = 2 + cb_stshi as usize;
        for istd in 0..cstd.min(0x0FFE) {
            let Some(cb) = u16_at(b, o) else { break };
            let std = b.get(o + 2..o + 2 + cb as usize).unwrap_or(&[]);
            o += 2 + cb as usize;
            out.styles.push(if cb == 0 {
                None
            } else {
                std_record(istd as u16, std, cb_base)
            });
        }
        out
    }

    pub fn get(&self, istd: u16) -> Option<&Style> {
        self.styles.get(istd as usize)?.as_ref()
    }

    /// The `basedOn` chain from the root down to `istd`.
    fn chain(&self, istd: u16) -> Vec<&Style> {
        let mut out = Vec::new();
        let mut at = Some(istd);
        while let Some(s) = at.and_then(|i| self.get(i)) {
            if out.len() >= MAX_DEPTH || out.iter().any(|o: &&Style| o.istd == s.istd) {
                break;
            }
            out.push(s);
            at = s.base;
        }
        out.reverse();
        out
    }

    /// Character properties a style gives with inheritance resolved.
    pub fn chp(&self, istd: u16) -> Chp {
        let mut chp = Chp::default();
        for s in self.chain(istd) {
            let base = chp.clone();
            chp.apply(&s.chpx, &base);
        }
        chp
    }

    /// Character properties of a style's own sprms, toggles resolved against its base.
    pub fn own_chp(&self, s: &Style) -> Chp {
        let base = s.base.map(|b| self.chp(b)).unwrap_or_default();
        let mut chp = Chp::default();
        chp.apply(&s.chpx, &base);
        chp
    }

    /// Paragraph properties a style's own sprms set.
    pub fn own_pap(&self, s: &Style) -> Pap {
        let mut pap = Pap::default();
        pap.apply(&s.papx);
        pap
    }

    /// The docx style id of an istd (built-in names for the common styles).
    pub fn id(&self, istd: u16) -> String {
        match self.get(istd) {
            Some(s) => match s.sti {
                0 => "Normal".into(),
                1..=9 => format!("Heading{}", s.sti),
                65 => "DefaultParagraphFont".into(),
                105 => "TableNormal".into(),
                107 => "NoList".into(),
                _ => {
                    let clean: String = s
                        .name
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect();
                    format!(
                        "{}{istd}",
                        if clean.is_empty() {
                            "Style"
                        } else {
                            clean.as_str()
                        }
                    )
                }
            },
            None => "Normal".into(),
        }
    }
}

fn std_record(istd: u16, std: &[u8], cb_base: usize) -> Option<Style> {
    let w0 = u16_at(std, 0)?;
    let w1 = u16_at(std, 2)?;
    let w2 = u16_at(std, 4)?;
    let kind = match w1 & 0xF {
        1 => Kind::Para,
        2 => Kind::Char,
        3 => Kind::Table,
        4 => Kind::List,
        _ => return None,
    };
    let opt = |v: u16| (v != NIL).then_some(v);
    let cch = u16_at(std, cb_base).unwrap_or(0) as usize;
    let name: Vec<u16> = (0..cch)
        .map_while(|i| u16_at(std, cb_base + 2 + i * 2))
        .collect();
    // UPXs start on an even offset after the name and its terminator.
    let mut o = cb_base + 2 + cch * 2 + 2;
    o += o & 1;
    let mut upx = Vec::new();
    for _ in 0..(w2 & 0xF) {
        let Some(cb) = u16_at(std, o) else { break };
        upx.push(std.get(o + 2..o + 2 + cb as usize).unwrap_or(&[]));
        o += 2 + cb as usize;
        o += o & 1;
    }
    // Paragraph UPX = istd + grpprl.
    let papx = |u: Option<&&[u8]>| u.and_then(|u| u.get(2..)).unwrap_or(&[]).to_vec();
    let (papx, chpx) = match kind {
        Kind::Para => (
            papx(upx.first()),
            upx.get(1).map(|u| u.to_vec()).unwrap_or_default(),
        ),
        Kind::Char => (
            Vec::new(),
            upx.first().map(|u| u.to_vec()).unwrap_or_default(),
        ),
        Kind::Table => (
            papx(upx.get(1)),
            upx.get(2).map(|u| u.to_vec()).unwrap_or_default(),
        ),
        Kind::List => (papx(upx.first()), Vec::new()),
    };
    Some(Style {
        istd,
        sti: w0 & 0x0FFF,
        kind,
        name: String::from_utf16_lossy(&name),
        base: opt(w1 >> 4).filter(|b| *b != istd),
        next: opt(w2 >> 4),
        papx,
        chpx,
    })
}

/// What a font table entry (`FFN`, [MS-DOC] 2.9.83) says about a font besides its name: what
/// the converter writes to `word/fontTable.xml`, so the layout can pick a face of the same kind
/// when the font is missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct FontKind {
    /// `ff`: 0 any, 1 roman, 2 swiss, 3 modern, 4 script, 5 decorative.
    pub family: u8,
    /// `prq`: 0 default, 1 fixed, 2 variable pitch.
    pub pitch: u8,
    pub panose: [u8; 10],
    /// The alternative font name, if any.
    pub alt: Option<String>,
}

/// Font names and kinds by `ftc`.
pub(super) fn fonts(table: &[u8], fc: u32, lcb: u32) -> Vec<(String, FontKind)> {
    let Some(b) = (fc as usize)
        .checked_add(lcb as usize)
        .and_then(|end| table.get(fc as usize..end))
    else {
        return Vec::new();
    };
    let count = u16_at(b, 0).unwrap_or(0) as usize;
    let mut o = 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let Some(m1) = u8_at(b, o) else { break };
        let ffn = b.get(o..o + m1 as usize + 1).unwrap_or(&[]);
        let text: Vec<u16> = (40..ffn.len())
            .step_by(2)
            .map_while(|i| u16_at(ffn, i))
            .collect();
        let sz = |from: usize| {
            let s: Vec<u16> = text
                .get(from..)
                .unwrap_or(&[])
                .iter()
                .copied()
                .take_while(|c| *c != 0)
                .collect();
            String::from_utf16_lossy(&s)
        };
        let bits = u8_at(ffn, 1).unwrap_or(0);
        let alt = u8_at(ffn, 5)
            .filter(|i| *i > 0)
            .map(|i| sz(i as usize))
            .filter(|a| !a.is_empty());
        let mut panose = [0u8; 10];
        if let Some(p) = ffn.get(6..16) {
            panose.copy_from_slice(p);
        }
        let kind = FontKind {
            family: (bits >> 4) & 7,
            pitch: bits & 3,
            panose,
            alt,
        };
        out.push((sz(0), kind));
        o += m1 as usize + 1;
    }
    out
}
