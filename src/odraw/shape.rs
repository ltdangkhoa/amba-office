//! Shapes, groups and their properties ([MS-ODRAW] 2.2.13–2.2.40, 2.3).

use super::records::{types, Record};
use super::{i32_at, u16_at, u32_at};

/// Property ids ([MS-ODRAW] 2.3) the readers use.
pub mod pid {
    #![allow(missing_docs)]
    pub const ROTATION: u16 = 0x0004;
    pub const TXID: u16 = 0x0080;
    pub const DX_TEXT_LEFT: u16 = 0x0081;
    pub const DY_TEXT_TOP: u16 = 0x0082;
    pub const DX_TEXT_RIGHT: u16 = 0x0083;
    pub const DY_TEXT_BOTTOM: u16 = 0x0084;
    pub const WRAP_TEXT: u16 = 0x0085;
    pub const ANCHOR_TEXT: u16 = 0x0087;
    pub const CROP_TOP: u16 = 0x0100;
    pub const CROP_BOTTOM: u16 = 0x0101;
    pub const CROP_LEFT: u16 = 0x0102;
    pub const CROP_RIGHT: u16 = 0x0103;
    pub const PIB: u16 = 0x0104;
    pub const PIB_NAME: u16 = 0x0105;
    pub const GEO_LEFT: u16 = 0x0140;
    pub const GEO_TOP: u16 = 0x0141;
    pub const GEO_RIGHT: u16 = 0x0142;
    pub const GEO_BOTTOM: u16 = 0x0143;
    pub const VERTICES: u16 = 0x0145;
    pub const SEGMENT_INFO: u16 = 0x0146;
    pub const FILL_TYPE: u16 = 0x0180;
    pub const FILL_COLOR: u16 = 0x0181;
    pub const FILL_OPACITY: u16 = 0x0182;
    pub const FILL_BACK_COLOR: u16 = 0x0183;
    pub const FILL_BLIP: u16 = 0x0186;
    pub const FILL_ANGLE: u16 = 0x018B;
    pub const FILL_BOOLS: u16 = 0x01BF;
    pub const LINE_COLOR: u16 = 0x01C0;
    pub const LINE_OPACITY: u16 = 0x01C1;
    pub const LINE_WIDTH: u16 = 0x01CB;
    pub const LINE_DASHING: u16 = 0x01CE;
    pub const LINE_START_ARROW: u16 = 0x01D0;
    pub const LINE_END_ARROW: u16 = 0x01D1;
    pub const LINE_BOOLS: u16 = 0x01FF;
    pub const SHADOW_COLOR: u16 = 0x0201;
    pub const SHADOW_OFFSET_X: u16 = 0x0205;
    pub const SHADOW_OFFSET_Y: u16 = 0x0206;
    pub const SHADOW_BOOLS: u16 = 0x023F;
    pub const NAME: u16 = 0x0380;
    pub const DESCRIPTION: u16 = 0x0381;
    pub const POS_H: u16 = 0x038F;
    pub const POS_REL_H: u16 = 0x0390;
    pub const POS_V: u16 = 0x0391;
    pub const POS_REL_V: u16 = 0x0392;
    pub const TABLE_PROPERTIES: u16 = 0x03A0;
    pub const TABLE_ROW_PROPERTIES: u16 = 0x03A1;
    pub const GROUP_BOOLS: u16 = 0x03BF;
}

/// `FSP` flags ([MS-ODRAW] 2.2.40).
pub mod flags {
    #![allow(missing_docs)]
    pub const GROUP: u32 = 0x1;
    pub const CHILD: u32 = 0x2;
    pub const PATRIARCH: u32 = 0x4;
    pub const DELETED: u32 = 0x8;
    pub const OLE_SHAPE: u32 = 0x10;
    pub const FLIP_H: u32 = 0x40;
    pub const FLIP_V: u32 = 0x80;
    pub const CONNECTOR: u32 = 0x100;
    pub const BACKGROUND: u32 = 0x400;
}

/// One property of a property table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prop<'a> {
    /// Property id (14 bits).
    pub id: u16,
    /// The value is a BLIP index (`fBid`).
    pub bid: bool,
    /// The 32-bit value; for a complex property, the size of its data.
    pub value: u32,
    /// The data of a complex property.
    pub complex: Option<&'a [u8]>,
}

/// The merged property tables (`FOPT`, secondary and tertiary) of a shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Props<'a>(pub Vec<Prop<'a>>);

impl<'a> Props<'a> {
    /// Reads one property table record (`0xF00B`, `0xF121` or `0xF122`).
    pub fn read(rec: &Record<'a>) -> Props<'a> {
        let mut p = Props::default();
        p.add(rec);
        p
    }

    /// Appends the properties of another table; a later table does not replace an earlier
    /// value of the same id (lookups return the first).
    pub fn add(&mut self, rec: &Record<'a>) {
        let body = rec.body();
        let n = rec.instance as usize;
        let mut complex_at = n.saturating_mul(6).min(body.len());
        for i in 0..n {
            let Some(e) = body.get(i * 6..i * 6 + 6) else {
                break;
            };
            let opid = u16_at(e, 0);
            let value = u32_at(e, 2);
            let is_complex = opid & 0x8000 != 0;
            let complex = if is_complex {
                let end = complex_at.saturating_add(value as usize).min(body.len());
                let data = &body[complex_at..end];
                complex_at = end;
                Some(data)
            } else {
                None
            };
            self.0.push(Prop {
                id: opid & 0x3FFF,
                bid: opid & 0x4000 != 0,
                value,
                complex,
            });
        }
    }

    /// The value of `id`.
    pub fn get(&self, id: u16) -> Option<u32> {
        self.0.iter().find(|p| p.id == id).map(|p| p.value)
    }

    /// The data of complex property `id`.
    pub fn complex(&self, id: u16) -> Option<&'a [u8]> {
        self.0.iter().find(|p| p.id == id).and_then(|p| p.complex)
    }

    /// A Boolean of a bool-set property: `bit` is the value bit (0..15); its `fUse` bit is
    /// `bit + 16`. `None` when the property or its `fUse` bit is absent.
    pub fn flag(&self, id: u16, bit: u32) -> Option<bool> {
        let v = self.get(id)?;
        (v & (1 << (bit + 16)) != 0).then_some(v & (1 << bit) != 0)
    }

    /// A UTF-16 string property (shape name, description), without its terminator.
    pub fn string(&self, id: u16) -> Option<String> {
        let data = self.complex(id)?;
        let units: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// A colour property.
    pub fn color(&self, id: u16) -> Option<Color> {
        self.get(id).map(Color::from_u32)
    }
}

/// An `OfficeArtCOLORREF`: a colour that may refer to the host's scheme or palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// A direct RGB colour.
    Rgb(u8, u8, u8),
    /// An index into the host's colour scheme (`.ppt`: the slide's 8 scheme colours).
    Scheme(u8),
    /// An index into the host's palette (`.xls`).
    Palette(u16),
    /// A system colour index or a colour computed from another property; hosts usually
    /// fall back to a default.
    System(u16),
}

impl Color {
    /// Decodes the 32-bit value.
    pub fn from_u32(v: u32) -> Color {
        let [r, g, b, f] = v.to_le_bytes();
        if f & 0x08 != 0 {
            Color::Scheme(r)
        } else if f & 0x10 != 0 {
            Color::System(u16::from_le_bytes([r, g]))
        } else if f & 0x01 != 0 {
            Color::Palette(u16::from_le_bytes([r, g]))
        } else {
            Color::Rgb(r, g, b)
        }
    }
}

/// One shape or group of a drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape<'a> {
    /// Shape id.
    pub spid: u32,
    /// `MSOSPT` shape type (the `FSP` instance): 1 rectangle, 3 ellipse, 75 picture frame,
    /// 202 text box...
    pub shape_type: u16,
    /// `FSP` flags (see [`flags`]).
    pub flags: u32,
    /// The property tables.
    pub props: Props<'a>,
    /// For a group, its coordinate space (`FSPGR`: left, top, right, bottom).
    pub group_rect: Option<[i32; 4]>,
    /// For a child of a group, its rectangle in the group's space (`ChildAnchor`).
    pub child_anchor: Option<[i32; 4]>,
    /// The host's anchor record body (`ClientAnchor`), uninterpreted.
    pub client_anchor: Option<&'a [u8]>,
    /// The host's data container (`ClientData`), uninterpreted.
    pub client_data: Option<Record<'a>>,
    /// The host's text container (`ClientTextbox`), uninterpreted.
    pub client_textbox: Option<Record<'a>>,
    /// Members of a group, in z-order (back to front).
    pub children: Vec<Shape<'a>>,
    /// The `SpContainer` (or `SpgrContainer` for a group) bytes, unchanged.
    pub raw: &'a [u8],
    /// Offset of that container in its stream ([`Record::offset`]), so a writer can patch it.
    pub offset: usize,
}

impl<'a> Shape<'a> {
    /// Whether the shape is a group.
    pub fn is_group(&self) -> bool {
        self.flags & flags::GROUP != 0
    }

    /// The picture index of a picture, OLE preview or picture fill.
    pub fn pib(&self) -> Option<u32> {
        self.props.get(super::shape::pid::PIB).filter(|&p| p > 0)
    }

    /// Reads a shape container (`0xF004`) or a group container (`0xF003`, whose first
    /// member describes the group itself).
    pub fn read(rec: &Record<'a>) -> Option<Shape<'a>> {
        match rec.rec_type {
            types::SP_CONTAINER => Some(Self::leaf(rec)),
            types::SPGR_CONTAINER => {
                let mut members = rec.children.iter();
                let head = members.find(|c| c.rec_type == types::SP_CONTAINER)?;
                let mut group = Self::leaf(head);
                group.raw = rec.raw;
                group.offset = rec.offset;
                group.flags |= flags::GROUP;
                group.children = members.filter_map(Shape::read).collect();
                Some(group)
            }
            _ => None,
        }
    }

    fn leaf(rec: &Record<'a>) -> Shape<'a> {
        let mut s = Shape {
            spid: 0,
            shape_type: 0,
            flags: 0,
            props: Props::default(),
            group_rect: None,
            child_anchor: None,
            client_anchor: None,
            client_data: None,
            client_textbox: None,
            children: Vec::new(),
            raw: rec.raw,
            offset: rec.offset,
        };
        for c in &rec.children {
            let b = c.body();
            match c.rec_type {
                types::FSP => {
                    s.shape_type = c.instance;
                    s.spid = u32_at(b, 0);
                    s.flags = u32_at(b, 4);
                }
                types::FSPGR => s.group_rect = Some(rect(b)),
                types::FOPT | types::SECONDARY_FOPT | types::TERTIARY_FOPT => s.props.add(c),
                types::CHILD_ANCHOR => s.child_anchor = Some(rect(b)),
                types::CLIENT_ANCHOR => s.client_anchor = Some(b),
                types::CLIENT_DATA => s.client_data = Some(c.clone()),
                types::CLIENT_TEXTBOX => s.client_textbox = Some(c.clone()),
                _ => {}
            }
        }
        s
    }
}

fn rect(b: &[u8]) -> [i32; 4] {
    [i32_at(b, 0), i32_at(b, 4), i32_at(b, 8), i32_at(b, 12)]
}

/// The shapes of one drawing (`OfficeArtDgContainer`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawing<'a> {
    /// Drawing id and shape count from `FDG`.
    pub id: u16,
    /// The top-level group (patriarch); its children are the drawing's shapes.
    pub patriarch: Option<Shape<'a>>,
    /// The background shape, when the drawing has one.
    pub background: Option<Shape<'a>>,
}

impl<'a> Drawing<'a> {
    /// Reads a drawing container (`0xF002`).
    pub fn read(rec: &Record<'a>) -> Drawing<'a> {
        let mut d = Drawing {
            id: rec.child(types::FDG).map(|r| r.instance).unwrap_or(0),
            ..Drawing::default()
        };
        for c in &rec.children {
            match c.rec_type {
                types::SPGR_CONTAINER if d.patriarch.is_none() => d.patriarch = Shape::read(c),
                types::SP_CONTAINER => {
                    if let Some(s) = Shape::read(c) {
                        if s.flags & flags::BACKGROUND != 0 {
                            d.background = Some(s);
                        }
                    }
                }
                _ => {}
            }
        }
        d
    }

    /// The top-level shapes (the patriarch's members), deleted shapes left out.
    pub fn shapes(&self) -> impl Iterator<Item = &Shape<'a>> {
        self.patriarch
            .iter()
            .flat_map(|p| p.children.iter())
            .filter(|s| s.flags & flags::DELETED == 0)
    }
}
