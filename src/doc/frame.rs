//! Positioned paragraphs (frames) and positioned tables: the position sprms of a paragraph
//! or a row, written as `w:framePr` and `w:tblpPr`.

use std::fmt::Write as _;

use super::plc::{i16_at, u16_at, u8_at};

/// A paragraph frame (`sprmPPc`, `sprmPDxaAbs`, `sprmPDyaAbs`, `sprmPDxaWidth`, …).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Frame {
    /// `PositionCodeOperand`: pcVert in bits 4–5, pcHorz in bits 6–7.
    pub pc: Option<u8>,
    pub x: Option<i16>,
    pub y: Option<i16>,
    pub w: Option<u16>,
    /// `sprmPWHeightAbs`: height in the low 15 bits, the top bit set for "at least".
    pub h: Option<u16>,
    pub wrap: Option<u8>,
    pub from_x: Option<i16>,
    pub from_y: Option<i16>,
    /// `sprmPDcs`: a drop cap (drawn inline, not as a frame).
    pub drop_cap: bool,
}

impl Frame {
    /// Applies one paragraph sprm; false when `op` is not a frame sprm.
    pub fn apply(&mut self, op: u16, a: &[u8]) -> bool {
        match op {
            0x261B => self.pc = u8_at(a, 0),
            0x8418 => self.x = i16_at(a, 0),
            0x8419 => self.y = i16_at(a, 0),
            0x841A => self.w = u16_at(a, 0),
            0x442B => self.h = u16_at(a, 0),
            0x2423 => self.wrap = u8_at(a, 0),
            0x842F => self.from_x = i16_at(a, 0),
            0x842E => self.from_y = i16_at(a, 0),
            0x442C => self.drop_cap = u16_at(a, 0).is_some_and(|v| v & 7 != 0),
            _ => return false,
        }
        true
    }

    /// Whether the paragraph is positioned at all.
    pub fn is_set(&self) -> bool {
        !self.drop_cap
            && (self.pc.is_some() || self.x.is_some() || self.y.is_some() || self.w.is_some())
    }

    /// `w:framePr`, or nothing for a paragraph in the text flow.
    pub fn xml(&self) -> String {
        if !self.is_set() {
            return String::new();
        }
        let (v, h) = anchors(self.pc.unwrap_or(0));
        let mut s = String::from("<w:framePr");
        if let Some(w) = self.w.filter(|w| *w > 0) {
            let _ = write!(s, " w:w=\"{w}\"");
        }
        if let Some(hv) = self.h.filter(|v| v & 0x7FFF > 0) {
            let rule = if hv & 0x8000 != 0 { "atLeast" } else { "exact" };
            let _ = write!(s, " w:h=\"{}\" w:hRule=\"{rule}\"", hv & 0x7FFF);
        }
        let from_x = self.from_x.unwrap_or(0).max(0);
        let from_y = self.from_y.unwrap_or(0).max(0);
        if from_x > 0 {
            let _ = write!(s, " w:hSpace=\"{from_x}\"");
        }
        if from_y > 0 {
            let _ = write!(s, " w:vSpace=\"{from_y}\"");
        }
        let wrap = match self.wrap.unwrap_or(0) {
            1 => "notBeside",
            2 => "around",
            3 => "none",
            4 => "tight",
            5 => "through",
            _ => "auto",
        };
        let _ = write!(s, " w:wrap=\"{wrap}\" w:vAnchor=\"{v}\" w:hAnchor=\"{h}\"");
        match x_spec(self.x.unwrap_or(0)) {
            Ok(x) => {
                let _ = write!(s, " w:x=\"{x}\"");
            }
            Err(a) => {
                let _ = write!(s, " w:xAlign=\"{a}\"");
            }
        }
        match y_spec(self.y.unwrap_or(0)) {
            Ok(y) => {
                let _ = write!(s, " w:y=\"{y}\"");
            }
            Err(a) => {
                let _ = write!(s, " w:yAlign=\"{a}\"");
            }
        }
        s.push_str("/>");
        s
    }
}

/// A positioned table (`sprmTPc`, `sprmTDxaAbs`, `sprmTDyaAbs` and the distances from text).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct TblPos {
    pub pc: Option<u8>,
    pub x: Option<i16>,
    pub y: Option<i16>,
    /// left, top, right, bottom.
    pub from: [i16; 4],
}

impl TblPos {
    /// Applies one table sprm; false when `op` is not a position sprm.
    pub fn apply(&mut self, op: u16, a: &[u8]) -> bool {
        let v = i16_at(a, 0);
        match op {
            0x360D => self.pc = u8_at(a, 0),
            0x940E => self.x = v,
            0x940F => self.y = v,
            0x9410 => self.from[0] = v.unwrap_or(0),
            0x9411 => self.from[1] = v.unwrap_or(0),
            0x941E => self.from[2] = v.unwrap_or(0),
            0x941F => self.from[3] = v.unwrap_or(0),
            _ => return false,
        }
        true
    }

    pub fn is_set(&self) -> bool {
        self.pc.is_some() || self.x.is_some() || self.y.is_some()
    }

    /// `w:tblpPr`, or nothing for a table in the text flow.
    pub fn xml(&self) -> String {
        if !self.is_set() {
            return String::new();
        }
        let (v, h) = anchors(self.pc.unwrap_or(0));
        let [l, t, r, b] = self.from.map(|d| d.max(0));
        let mut s = format!(
            "<w:tblpPr w:leftFromText=\"{l}\" w:rightFromText=\"{r}\" w:topFromText=\"{t}\" \
             w:bottomFromText=\"{b}\" w:vertAnchor=\"{v}\" w:horzAnchor=\"{h}\""
        );
        match x_spec(self.x.unwrap_or(0)) {
            Ok(x) => {
                let _ = write!(s, " w:tblpX=\"{x}\"");
            }
            Err(a) => {
                let _ = write!(s, " w:tblpXSpec=\"{a}\"");
            }
        }
        match y_spec(self.y.unwrap_or(0)) {
            Ok(y) => {
                let _ = write!(s, " w:tblpY=\"{y}\"");
            }
            Err(a) => {
                let _ = write!(s, " w:tblpYSpec=\"{a}\"");
            }
        }
        s.push_str("/>");
        s
    }
}

/// Vertical and horizontal anchors of a `PositionCodeOperand`.
fn anchors(pc: u8) -> (&'static str, &'static str) {
    let v = match (pc >> 4) & 3 {
        1 => "page",
        2 => "text",
        _ => "margin",
    };
    let h = match (pc >> 6) & 3 {
        1 => "margin",
        2 => "page",
        _ => "text",
    };
    (v, h)
}

/// `XAS`: a position in twips, or one of the special alignments.
fn x_spec(x: i16) -> Result<i16, &'static str> {
    match x {
        -4 => Err("center"),
        -8 => Err("right"),
        -12 => Err("inside"),
        -16 => Err("outside"),
        x => Ok(x),
    }
}

/// `YAS`: a position in twips, or one of the special alignments.
fn y_spec(y: i16) -> Result<i16, &'static str> {
    match y {
        -4 => Err("top"),
        -8 => Err("center"),
        -12 => Err("bottom"),
        -16 => Err("inside"),
        -20 => Err("outside"),
        y => Ok(y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_writes_anchors_position_and_size() {
        let mut f = Frame::default();
        assert!(f.xml().is_empty());
        f.apply(0x261B, &[0x20 | 0x80]); // pcVert text, pcHorz page
        f.apply(0x8418, &(-4i16).to_le_bytes());
        f.apply(0x8419, &567i16.to_le_bytes());
        f.apply(0x841A, &2880u16.to_le_bytes());
        f.apply(0x442B, &(0x8000u16 | 400).to_le_bytes());
        f.apply(0x2423, &[2]);
        let x = f.xml();
        assert!(x.contains("w:w=\"2880\""), "{x}");
        assert!(x.contains("w:h=\"400\" w:hRule=\"atLeast\""), "{x}");
        assert!(x.contains("w:vAnchor=\"text\" w:hAnchor=\"page\""), "{x}");
        assert!(
            x.contains("w:xAlign=\"center\"") && x.contains("w:y=\"567\""),
            "{x}"
        );
        assert!(x.contains("w:wrap=\"around\""), "{x}");
    }

    #[test]
    fn drop_cap_is_not_a_frame() {
        let mut f = Frame::default();
        f.apply(0x8418, &100i16.to_le_bytes());
        f.apply(0x442C, &1u16.to_le_bytes());
        assert!(f.xml().is_empty());
    }

    #[test]
    fn table_position_writes_tblp_pr() {
        let mut t = TblPos::default();
        assert!(t.xml().is_empty());
        t.apply(0x360D, &[0x20]); // vertical: paragraph, horizontal: column
        t.apply(0x940E, &(-8i16).to_le_bytes());
        t.apply(0x940F, &2835i16.to_le_bytes());
        t.apply(0x9410, &180i16.to_le_bytes());
        let x = t.xml();
        assert!(
            x.contains("w:vertAnchor=\"text\" w:horzAnchor=\"text\""),
            "{x}"
        );
        assert!(
            x.contains("w:tblpXSpec=\"right\"") && x.contains("w:tblpY=\"2835\""),
            "{x}"
        );
        assert!(x.contains("w:leftFromText=\"180\""), "{x}");
    }
}
