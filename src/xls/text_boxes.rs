//! The OBJ and TXO records of a worksheet (X2P-F4): what kind of object each drawing shape
//! is (`ftCmo.ot`) and the text of every text box, so text boxes and simple shapes reach the
//! xlsx twin's drawing. Shapes and OBJ records pair in drawing order (one OBJ per shape with
//! client data), as do shapes with a client text box and TXO records.

/// `ftCmo.ot` values used here.
pub mod ot {
    pub const LINE: u16 = 0x01;
    pub const RECTANGLE: u16 = 0x02;
    pub const OVAL: u16 = 0x03;
    pub const ARC: u16 = 0x04;
    pub const CHART: u16 = 0x05;
    pub const TEXT_BOX: u16 = 0x06;
    pub const POLYGON: u16 = 0x09;
    pub const OFFICE_ART: u16 = 0x1E;
}

/// Most text kept per text box, characters.
const MAX_TEXT: usize = 32_767;

/// A TXO record's text and alignment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBox {
    pub text: String,
    /// 1 left, 2 centred, 3 right, 4 justified.
    pub h_align: u8,
    /// 1 top, 2 middle, 3 bottom, 4 justified.
    pub v_align: u8,
}

/// The sheet's OBJ and TXO records, in stream order.
#[derive(Default)]
pub struct ObjectRecords {
    /// `ot` of every OBJ record.
    pub kinds: Vec<u16>,
    pub texts: Vec<TextBox>,
    /// The embedded charts, in stream order (each follows its OBJ of kind chart).
    pub charts: Vec<super::chart::BiffChart>,
}

impl ObjectRecords {
    /// OBJ: the first sub-record is ftCmo (ft 0x15) with `ot` after ft and cb.
    pub fn obj(&mut self, body: &[u8]) {
        let ot = match body {
            [0x15, 0x00, _, _, a, b, ..] => u16::from_le_bytes([*a, *b]),
            _ => 0,
        };
        self.kinds.push(ot);
    }

    /// TXO with its CONTINUE parts joined (`breaks`): the text starts at the first part, and
    /// each part restarts with its own high-byte flag; the formatting runs after the text
    /// are not read.
    pub fn txo(&mut self, body: &[u8], breaks: &[usize]) {
        let u16_at = |i: usize| {
            body.get(i..i + 2)
                .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
        };
        let grbit = u16_at(0);
        let mut left = usize::from(u16_at(10)).min(MAX_TEXT);
        let mut units: Vec<u16> = Vec::new();
        for (i, start) in breaks.iter().enumerate() {
            let end = breaks.get(i + 1).copied().unwrap_or(body.len());
            let Some((flag, chars)) = body.get(*start..end).and_then(<[u8]>::split_first) else {
                break;
            };
            if left == 0 {
                break;
            }
            let before = units.len();
            if flag & 1 == 1 {
                units.extend(
                    chars
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .take(left)
                        .map(|c| u16::from_le_bytes(*c)),
                );
            } else {
                units.extend(chars.iter().take(left).map(|b| u16::from(*b)));
            }
            left -= units.len() - before;
        }
        self.texts.push(TextBox {
            text: String::from_utf16_lossy(&units),
            h_align: ((grbit >> 1) & 7) as u8,
            v_align: ((grbit >> 4) & 7) as u8,
        });
    }
}
