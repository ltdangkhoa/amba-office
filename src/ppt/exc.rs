//! Paragraph and character exceptions (`TextPFException`, `TextCFException`, [MS-PPT]
//! 2.9.18, 2.9.21) kept as their stored fields, so a writer changes only the fields an edit
//! sets and copies the rest (tab stops, East Asian fonts, ...) byte for byte.

/// Field groups in stored order: the mask bits that make a field present, and its size
/// (`0`: tab stops, a count then 4 bytes each).
const PF: &[(u32, usize)] = &[
    (0x000F, 2),
    (0x0080, 2),
    (0x0010, 2),
    (0x0040, 2),
    (0x0020, 4),
    (0x0800, 2),
    (0x1000, 2),
    (0x2000, 2),
    (0x4000, 2),
    (0x0100, 2),
    (0x0400, 2),
    (0x8000, 2),
    (0x10_0000, 0),
    (0x1_0000, 2),
    (0xE_0000, 2),
    (0x20_0000, 2),
];
const CF: &[(u32, usize)] = &[
    (0x3EB7, 2),
    (0x1_0000, 2),
    (0x20_0000, 2),
    (0x40_0000, 2),
    (0x80_0000, 2),
    (0x2_0000, 2),
    (0x4_0000, 4),
    (0x8_0000, 2),
];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Table {
    #[default]
    Pf,
    Cf,
}

impl Table {
    fn groups(self) -> &'static [(u32, usize)] {
        match self {
            Table::Pf => PF,
            Table::Cf => CF,
        }
    }
}

/// One exception: its mask, the bytes of each present field group, and whatever follows
/// the groups we know (copied unchanged).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Exc {
    mask: u32,
    fields: Vec<(u32, Vec<u8>)>,
    tail: Vec<u8>,
    table: Table,
}

impl Exc {
    /// A paragraph exception from its stored bytes (empty: no field set).
    pub fn pf(raw: &[u8]) -> Exc {
        Self::parse(raw, Table::Pf)
    }

    /// A character exception from its stored bytes (empty: no field set).
    pub fn cf(raw: &[u8]) -> Exc {
        Self::parse(raw, Table::Cf)
    }

    fn parse(raw: &[u8], table: Table) -> Exc {
        let mut e = Exc {
            table,
            ..Exc::default()
        };
        if raw.len() < 4 {
            return e;
        }
        e.mask = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let mut at = 4;
        for &(group, size) in table.groups() {
            if e.mask & group == 0 {
                continue;
            }
            let n = if size == 0 {
                let count = raw
                    .get(at..at + 2)
                    .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
                2 + count as usize * 4
            } else {
                size
            };
            let Some(b) = raw.get(at..at + n) else {
                break;
            };
            e.fields.push((group, b.to_vec()));
            at += n;
        }
        e.tail = raw.get(at..).unwrap_or_default().to_vec();
        e
    }

    fn field(&self, group: u32) -> Option<&[u8]> {
        self.fields
            .iter()
            .find(|f| f.0 == group)
            .map(|f| f.1.as_slice())
    }

    fn put(&mut self, group: u32, bits: u32, bytes: Vec<u8>) {
        self.mask |= bits;
        match self.fields.iter_mut().find(|f| f.0 == group) {
            Some(f) => f.1 = bytes,
            None => self.fields.push((group, bytes)),
        }
    }

    /// Sets a bit of a flags field (`bulletFlags`, `fontStyle`) and its mask bit.
    fn flag(&mut self, group: u32, mask_bit: u32, value_bit: u16, on: bool) {
        let mut v = self
            .field(group)
            .and_then(|b| b.get(0..2))
            .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if on {
            v |= value_bit;
        } else {
            v &= !value_bit;
        }
        self.put(group, mask_bit, v.to_le_bytes().to_vec());
    }

    /// Paragraph: bullet on or off.
    pub fn set_bullet(&mut self, on: bool) {
        self.flag(0x000F, 0x1, 0x1, on);
    }

    /// Paragraph: the bullet character.
    pub fn set_bullet_char(&mut self, c: char) {
        let u = c.encode_utf16(&mut [0; 2])[0];
        self.put(0x0080, 0x80, u.to_le_bytes().to_vec());
    }

    /// Paragraph: alignment (0 left, 1 centre, 2 right, 3 justify, 4 distributed).
    pub fn set_align(&mut self, a: u16) {
        self.put(0x0800, 0x800, a.to_le_bytes().to_vec());
    }

    /// Paragraph: left margin and first-line indent, in master units.
    pub fn set_margins(&mut self, left: u16, indent: u16) {
        self.put(0x0100, 0x100, left.to_le_bytes().to_vec());
        self.put(0x0400, 0x400, indent.to_le_bytes().to_vec());
    }

    /// Character: bold (1), italic (2) or underline (4), the `fontStyle` bits.
    pub fn set_style(&mut self, bit: u16, on: bool) {
        self.flag(0x3EB7, bit as u32, bit, on);
    }

    /// Character: size in points.
    pub fn set_size(&mut self, pt: u16) {
        self.put(0x2_0000, 0x2_0000, pt.to_le_bytes().to_vec());
    }

    /// Character: an RGB colour.
    pub fn set_rgb(&mut self, [r, g, b]: [u8; 3]) {
        self.put(0x4_0000, 0x4_0000, vec![r, g, b, 0xFE]);
    }

    /// The stored bytes: mask, the field groups in their order, then the kept tail.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.mask.to_le_bytes().to_vec();
        for &(group, size) in self.table.groups() {
            if self.mask & group != 0 {
                match self.field(group) {
                    Some(b) => out.extend_from_slice(b),
                    None => out.extend(vec![0; size.max(2)]),
                }
            }
        }
        out.extend_from_slice(&self.tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ppt::text::{read_cf_for_tests, read_pf_for_tests};

    #[test]
    fn unknown_fields_survive_and_set_fields_change() {
        // Bullet flags, tab stops (one stop), alignment.
        let mut raw = (0x1u32 | 0x10_0000 | 0x800).to_le_bytes().to_vec();
        raw.extend([1, 0]);
        raw.extend([2, 0]);
        raw.extend([1, 0, 9, 9, 9, 9]);
        let e = Exc::pf(&raw);
        assert_eq!(e.encode(), raw);
        let mut e2 = e.clone();
        e2.set_align(1);
        e2.set_bullet(false);
        let out = e2.encode();
        assert_eq!(&out[8..14], &[1, 0, 9, 9, 9, 9]);
        let back = read_pf_for_tests(&out);
        assert_eq!((back.align, back.bullet), (Some(1), Some(false)));
        let mut c = Exc::cf(&[]);
        c.set_style(1, true);
        c.set_size(28);
        c.set_rgb([1, 2, 3]);
        let cf = read_cf_for_tests(&c.encode());
        assert_eq!(
            (cf.bold, cf.size, cf.color),
            (Some(true), Some(28), Some(0xFE03_0201))
        );
    }
}
