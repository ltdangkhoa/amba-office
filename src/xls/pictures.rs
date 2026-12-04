//! Pictures on a worksheet: the `MSODRAWING` records of the sheet hold its OfficeArt drawing
//! (shapes, client anchors), the `MSODRAWINGGROUP` record of the workbook the BLIP store with
//! the pictures embedded ([`crate::odraw`]). Every shape with a picture index becomes a
//! picture anchored on its cells; an EMF or WMF picture is kept as a metafile and drawn by the
//! viewer ([`crate::metafile`]), and one that cannot be drawn (or a PICT) is a labelled
//! placeholder that says why (Decision D7). Text boxes, lines, preset and freeform shapes and
//! groups of them are drawn (X2P-F4, X2P-F4c), in drawing order; embedded charts point at
//! their chart ([`super::chart`]). Notes, form controls and other objects are counted, not
//! drawn.

use std::collections::HashMap;

use super::text_boxes::{ot, ObjectRecords, TextBox};
use crate::metafile;
use crate::odraw::records;
use crate::odraw::shape::{flags, pid, Color};
use crate::odraw::{to_dml, BlipKind, BlipStore, Drawing, Limits, Shape};

/// A picture file of the package (`xl/media/imageN.ext`).
pub struct Media {
    pub ext: &'static str,
    pub mime: &'static str,
    pub data: Vec<u8>,
}

/// What an anchored picture shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// A text box, line, preset or freeform shape (X2P-F4).
    Shape(ShapeBody),
    /// The media file with this index.
    File(usize),
    /// The sheet's embedded chart with this index ([`ObjectRecords::charts`], X2P-F4c).
    Chart(usize),
    /// A metafile that cannot be drawn (`emf`, `wmf`, `pict`) and why: a labelled box.
    Placeholder(&'static str, String),
    /// A group: its coordinate space (x, y, width, height) and members, back to front.
    Group([i64; 4], Vec<Member>),
}

/// A member of a group: its box in the group's space and what it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub rect: [i64; 4],
    pub name: String,
    pub shown: Shown,
}

/// A cell and the offset into it: column or row, then the offset (columns in 1/1024 of the
/// cell's width, rows in 1/256 of its height).
pub type Corner = (u16, u16);

/// A shape's DrawingML, ready for the twin's drawing but for its size: the `a:xfrm`
/// attributes (rotation, flips), geometry with fill and line, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeBody {
    pub xfrm_attrs: String,
    pub props: String,
    pub body_pr: String,
    pub text: Option<TextBox>,
    pub line: bool,
}

/// One picture of a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// The OfficeArt shape id of the top-level shape (0 for a chart sheet's chart).
    pub spid: u32,
    /// Top-left: (column, offset), (row, offset).
    pub from: (Corner, Corner),
    /// Bottom-right, as `from`.
    pub to: (Corner, Corner),
    pub name: String,
    pub descr: String,
    pub shown: Shown,
}

/// Pictures and files of a workbook while its sheets are read.
#[derive(Default)]
pub struct Pictures {
    pub media: Vec<Media>,
    by_pib: HashMap<u32, usize>,
    /// Shapes of the sheets that are not drawn.
    pub shapes_left: usize,
    /// The workbook palette (`icv` 8 onwards), for shape colours that refer to it.
    pub palette: Vec<u32>,
}

/// Most pictures kept per sheet.
const MAX_PER_SHEET: usize = 1000;

/// OBJ kinds drawn as shapes: line, rectangle, oval, arc, text box, polygon, office art.
const SHAPE_KINDS: [u16; 7] = [
    ot::LINE,
    ot::RECTANGLE,
    ot::OVAL,
    ot::ARC,
    ot::TEXT_BOX,
    ot::POLYGON,
    ot::OFFICE_ART,
];

/// Where the reader is in the sheet's OBJ and TXO records (one OBJ per shape, one TXO per
/// shape with a client text box, in drawing order).
struct At<'o> {
    objects: &'o ObjectRecords,
    obj: usize,
    txo: usize,
}

impl At<'_> {
    /// The OBJ kind and TXO text of the next shape.
    fn next(&mut self, s: &Shape<'_>) -> (Option<u16>, Option<TextBox>) {
        self.obj += 1;
        let kind = self.objects.kinds.get(self.obj - 1).copied();
        let text = s.client_textbox.as_ref().and_then(|_| {
            self.txo += 1;
            self.objects.texts.get(self.txo - 1).cloned()
        });
        (kind, text)
    }
}

impl Pictures {
    /// The pictures of one sheet's `drawing` bytes, from the workbook's `group` bytes.
    pub fn read(&mut self, group: &[u8], drawing: &[u8], objects: &ObjectRecords) -> Vec<Picture> {
        let limits = Limits::default();
        if drawing.is_empty() {
            return Vec::new();
        }
        let Ok(top) = records::parse(drawing, 0, &limits) else {
            return Vec::new();
        };
        let parsed = records::parse(group, 0, &limits).unwrap_or_default();
        let store = parsed.first().map(BlipStore::read).unwrap_or_default();
        let mut out = Vec::new();
        for rec in top
            .iter()
            .filter(|r| r.rec_type == records::types::DG_CONTAINER)
        {
            let d = Drawing::read(rec);
            let mut at = At {
                objects,
                obj: 0,
                txo: 0,
            };
            for s in d.shapes() {
                self.top(s, &store, &limits, &mut at, &mut out);
            }
        }
        out
    }

    /// A top-level shape: anchored on its cells.
    fn top(
        &mut self,
        s: &Shape<'_>,
        store: &BlipStore<'_>,
        limits: &Limits,
        at: &mut At<'_>,
        out: &mut Vec<Picture>,
    ) {
        let (kind, text) = at.next(s);
        let chart = (kind == Some(ot::CHART)).then(|| {
            at.objects.kinds[..at.obj - 1]
                .iter()
                .filter(|k| **k == ot::CHART)
                .count()
        });
        let shown = match chart {
            Some(i) if i < at.objects.charts.len() => Some(Shown::Chart(i)),
            Some(_) => None,
            None => self.shown(s, kind, text, store, limits, at),
        };
        let anchor = s.client_anchor.filter(|a| a.len() >= 18);
        let (Some(shown), Some(a), true) = (shown, anchor, out.len() < MAX_PER_SHEET) else {
            self.shapes_left += 1;
            return;
        };
        let w = |i: usize| u16::from_le_bytes([a[i], a[i + 1]]);
        let name = s.props.string(pid::NAME).unwrap_or_else(|| match chart {
            Some(i) => at.objects.charts[i]
                .title_text()
                .map_or_else(|| format!("Chart {}", i + 1), str::to_string),
            None => format!("Picture {}", out.len() + 1),
        });
        out.push(Picture {
            spid: s.spid,
            from: ((w(2), w(4)), (w(6), w(8))),
            to: ((w(10), w(12)), (w(14), w(16))),
            name,
            descr: s.props.string(pid::DESCRIPTION).unwrap_or_default(),
            shown,
        });
    }

    /// What a shape or group shows, `None` when it is not drawn. A group reads its members'
    /// OBJ and TXO records in order, drawn or not.
    fn shown(
        &mut self,
        s: &Shape<'_>,
        kind: Option<u16>,
        text: Option<TextBox>,
        store: &BlipStore<'_>,
        limits: &Limits,
        at: &mut At<'_>,
    ) -> Option<Shown> {
        if s.is_group() {
            let mut members = Vec::new();
            for c in s.children.iter().filter(|c| c.flags & flags::DELETED == 0) {
                let (k, t) = at.next(c);
                let shown = if k == Some(ot::CHART) {
                    None
                } else {
                    self.shown(c, k, t, store, limits, at)
                };
                match (shown, c.child_anchor) {
                    (Some(shown), Some([l, t, r, b])) => {
                        let rect = [l, t, r - l, b - t].map(i64::from);
                        members.push(Member {
                            rect: if c.is_group() {
                                rect
                            } else {
                                to_dml::unrotated(rect, &c.props)
                            },
                            name: c
                                .props
                                .string(pid::NAME)
                                .unwrap_or_else(|| format!("Shape {}", c.spid)),
                            shown,
                        });
                    }
                    _ => self.shapes_left += 1,
                }
            }
            let space = s
                .group_rect
                .map(|[l, t, r, b]| [l, t, r - l, b - t].map(i64::from))?;
            return (!members.is_empty()).then_some(Shown::Group(space, members));
        }
        if let Some(pib) = s.pib() {
            let kind = store.entries.get(pib as usize - 1).and_then(|e| e.kind);
            if kind == Some(BlipKind::Pict) {
                return Some(Shown::Placeholder("pict", "PICT is not drawn".into()));
            }
            return match self.file(store, pib, limits) {
                Ok(i) => Some(Shown::File(i)),
                Err(Lost::Stand(ext, why)) => Some(Shown::Placeholder(ext, why)),
                Err(Lost::Missing) => None,
            };
        }
        if !kind.is_some_and(|k| SHAPE_KINDS.contains(&k)) {
            return None;
        }
        Some(Shown::Shape(self.body(s, kind == Some(ot::LINE), text)))
    }

    /// A shape's geometry, fill, line and text.
    fn body(&self, s: &Shape<'_>, line_obj: bool, text: Option<TextBox>) -> ShapeBody {
        let line = to_dml::is_line(s.shape_type) || line_obj;
        let xfrm = to_dml::xfrm(s, [0, 0, 0, 0]);
        let shape_type = if line && !to_dml::is_line(s.shape_type) {
            20
        } else {
            s.shape_type
        };
        let resolve = |c: Color| self.color(c);
        let geometry = match shape_type {
            0 => to_dml::cust_geom(&s.props).unwrap_or_else(|| to_dml::geometry(1)),
            t => to_dml::geometry(t),
        };
        ShapeBody {
            xfrm_attrs: xfrm[7..xfrm.find('>').unwrap_or(7)].to_string(),
            props: format!(
                "{geometry}{}{}",
                if line {
                    "<a:noFill/>".to_string()
                } else {
                    to_dml::fill(s, &resolve)
                },
                to_dml::line(s, &resolve, false)
            ),
            body_pr: to_dml::body_pr(&s.props),
            text,
            line,
        }
    }

    /// An OfficeArt colour that refers to the workbook palette: Excel writes the `icv` of a
    /// shape colour as a scheme or palette index (64 is the system text colour, 65 the
    /// window background).
    fn color(&self, c: Color) -> Option<[u8; 3]> {
        const BUILTIN: [u32; 8] = [
            0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
        ];
        let icv = match c {
            Color::Scheme(i) => usize::from(i),
            Color::Palette(i) => usize::from(i),
            _ => return None,
        };
        let rgb = match icv {
            0..=7 => BUILTIN[icv],
            64 => 0x000000,
            65 => 0xFFFFFF,
            _ => *self.palette.get(icv - 8)?,
        };
        let [_, r, g, b] = rgb.to_be_bytes();
        Some([r, g, b])
    }

    /// The media file of picture `pib`, added once.
    fn file(&mut self, store: &BlipStore<'_>, pib: u32, limits: &Limits) -> Result<usize, Lost> {
        if let Some(i) = self.by_pib.get(&pib) {
            return Ok(*i);
        }
        let blip = store.picture(pib, None, limits).ok_or(Lost::Missing)?;
        if blip.kind.is_metafile() {
            if let Err(e) = metafile::check(&blip.data, &metafile::Limits::default()) {
                return Err(Lost::Stand(blip.kind.extension(), e.to_string()));
            }
        }
        self.media.push(Media {
            ext: blip.kind.extension(),
            mime: blip.kind.mime(),
            data: blip.data,
        });
        self.by_pib.insert(pib, self.media.len() - 1);
        Ok(self.media.len() - 1)
    }
}

/// Why a picture has no media file.
enum Lost {
    /// Its data is missing or unreadable.
    Missing,
    /// A metafile that cannot be drawn, and why.
    Stand(&'static str, String),
}
