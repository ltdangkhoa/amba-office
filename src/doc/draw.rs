//! Pictures, shapes and text boxes of a `.doc` ([MS-DOC] 2.9.192 `PICFAndOfficeArtData`,
//! 2.9.253 `FSPA`), read through [`crate::odraw`] into descriptions that `xml_body` writes
//! as `w:drawing`.
//!
//! - **Inline pictures:** a `0x01` character whose `sprmCPicLocation` points into the `Data`
//!   stream at a `PICF` (size, scale), an OfficeArt shape and the BLIPs of that picture.
//!   They are read the first time the writer asks for one.
//! - **Floating shapes:** a `0x08` character, located by CP in the `PlcfSpa` (position, wrap,
//!   z-order), whose shape is found by id in the `OfficeArtContent` (`fcDggInfo`). BLIPs
//!   are read from the `WordDocument` stream through the BLIP store.
//! - **Text boxes:** a shape with a text id (`lTxid`) takes the paragraphs of its CP range in
//!   the text box story (`PlcftxbxTxt`).
//!
//! EMF, WMF and PICT pictures become a labelled placeholder (Decision D7).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::metafile;
use crate::odraw::records::{self, types};
use crate::odraw::shape::{flags, pid};
use crate::odraw::{to_dml, BlipKind, BlipStore, Drawing, Limits, Shape};

use super::fib::{pair, Fib};
use super::model::{Para, Story};
use super::plc::{i16_at, i32_at, u16_at, u32_at, Plc};
use super::story::Ctx;
use super::subdoc;

/// EMU per twip.
/// Why a PICT picture is a placeholder.
const PICT_WHY: &str = "PICT is not drawn";

const EMU_TWIP: i64 = 635;
/// Pictures past this many bytes in all are left out.
const MAX_MEDIA: usize = 256 * 1024 * 1024;
/// `FSPA` is 26 bytes.
const FSPA_LEN: usize = 26;
/// Groups nested deeper than this are not drawn.
const MAX_GROUP_DEPTH: usize = 8;

/// A picture file of the package (`word/media/imageN.ext`).
pub(super) struct Media {
    pub name: String,
    pub ext: &'static str,
    pub mime: &'static str,
    pub data: Vec<u8>,
}

/// What a drawing shows.
#[derive(Clone)]
pub(super) enum Content {
    /// A picture: its media index, the crop (left, top, right, bottom in 1/100000) and the
    /// `spPr` body.
    Picture {
        media: usize,
        crop: [i64; 4],
        sp_pr: String,
    },
    /// A shape without text.
    Shape { sp_pr: String },
    /// A text box: its `spPr`, `bodyPr` and its story (header stories flag, box number).
    TextBox {
        sp_pr: String,
        body_pr: String,
        story: Option<(usize, usize)>,
    },
    /// A metafile (`emf`, `wmf`, `pict`), drawn as a labelled box.
    Metafile(&'static str, String),
}

/// A drawing with its size.
#[derive(Clone)]
pub(super) struct Drawn {
    pub name: String,
    pub descr: String,
    /// Size in EMU.
    pub w: i64,
    pub h: i64,
    pub content: Content,
}

/// Where a floating drawing sits and how text flows around it.
#[derive(Clone)]
pub(super) struct Place {
    /// Offsets in EMU from the reference.
    pub x: i64,
    pub y: i64,
    pub h_rel: &'static str,
    pub v_rel: &'static str,
    /// An alignment that replaces the offset (`left`, `center`, ... / `top`, ...).
    pub h_align: Option<&'static str>,
    pub v_align: Option<&'static str>,
    /// `wrapSquare`, `wrapTopAndBottom`, `wrapNone`, `wrapTight` or `wrapThrough`.
    pub wrap: &'static str,
    /// `bothSides`, `left`, `right` or `largest`.
    pub wrap_text: &'static str,
    pub behind: bool,
    /// Drawing order: the shape's position in the `PlcfSpa`.
    pub z: u32,
}

#[derive(Clone)]
pub(super) struct Float {
    pub drawn: Drawn,
    pub place: Place,
}

/// The drawings of a document.
#[derive(Default)]
pub(super) struct Art {
    /// The `Data` stream, where inline pictures are.
    data: Vec<u8>,
    /// Floating shapes by the CP of their anchor: main text, then headers (CP relative to the
    /// header story).
    pub main: HashMap<u32, Vec<Float>>,
    pub header: HashMap<u32, Vec<Float>>,
    /// Text box stories of the main text (index 0) and of headers and footers (1), by box.
    pub boxes: [Vec<Vec<Para>>; 2],
    inline: RefCell<HashMap<u32, Option<Drawn>>>,
    media: RefCell<Vec<Media>>,
    /// Pictures that could not be read and shapes that are not drawn (WordArt).
    pub skipped: Cell<usize>,
    /// Metafile pictures drawn as a placeholder.
    pub metafiles: Cell<usize>,
}

/// One OfficeArt picture source: the BLIP store and the stream its entries point into.
struct Source<'a> {
    store: BlipStore<'a>,
    delay: &'a [u8],
}

impl Art {
    /// Reads the floating shapes and text boxes. `ctx` reads the text box stories.
    pub fn read(
        fib: &Fib,
        wd: &[u8],
        table: &[u8],
        data: &[u8],
        stories: &[Story],
        ctx: &Ctx<'_>,
    ) -> Art {
        let mut art = Art {
            data: data.to_vec(),
            ..Art::default()
        };
        let (fc, lcb) = fib.pair(pair::DGG_INFO);
        let Some(bytes) = (fc as usize)
            .checked_add(lcb as usize)
            .and_then(|end| table.get(fc as usize..end))
            .filter(|b| !b.is_empty())
        else {
            return art;
        };
        let limits = Limits::default();
        let Ok(dgg) = records::parse_one(bytes, 0, &limits) else {
            return art;
        };
        let source = Source {
            store: BlipStore::read(&dgg),
            delay: wd,
        };
        // Drawings follow the group: a label byte (`dgglbl`: 0 main, 1 header) and a drawing
        // container ([MS-DOC] 2.9.172 `OfficeArtWordDrawing`).
        let mut at = dgg.raw.len();
        let mut drawings: [Option<Drawing<'_>>; 2] = [None, None];
        while let Some(&label) = bytes.get(at) {
            let Ok(rec) = records::parse_one(&bytes[at + 1..], at + 1, &limits) else {
                break;
            };
            at += 1 + rec.raw.len();
            if let Some(slot) = drawings.get_mut(label as usize) {
                *slot = Some(Drawing::read(&rec));
            }
        }
        let kinds = [
            (pair::PLC_SPA_MOM, pair::PLCF_TXBX_TXT, "textboxes"),
            (
                pair::PLC_SPA_HDR,
                pair::PLCF_HDR_TXBX_TXT,
                "header_textboxes",
            ),
        ];
        for (slot, (spa_pair, box_pair, kind)) in kinds.into_iter().enumerate() {
            let Some(drawing) = &drawings[slot] else {
                continue;
            };
            art.boxes[slot] = text_boxes(fib, table, box_pair, kind, stories, ctx);
            let (fc, lcb) = fib.pair(spa_pair);
            let Ok(spa) = Plc::read(table, fc, lcb, FSPA_LEN, "the PlcfSpa") else {
                continue;
            };
            let mut shapes = HashMap::new();
            for s in drawing.shapes() {
                index(s, &mut shapes);
            }
            let mut found = HashMap::new();
            for i in 0..spa.len() {
                let f = spa.data(i);
                let Some(shape) = shapes.get(&u32_at(f, 0).unwrap_or(0)) else {
                    continue;
                };
                let fl = art.floats(shape, f, i as u32, slot, &source);
                if !fl.is_empty() {
                    found.insert(spa.cps[i], fl);
                }
            }
            if slot == 0 {
                art.main = found;
            } else {
                art.header = found;
            }
        }
        art
    }

    /// Runs `f` over the picture files collected so far.
    pub fn with_media<R>(&self, f: impl FnOnce(&[Media]) -> R) -> R {
        f(&self.media.borrow())
    }

    /// Adds a picture file; `None` over the size cap.
    fn add_media(&self, kind: BlipKind, data: Vec<u8>) -> Option<usize> {
        let mut media = self.media.borrow_mut();
        let total: usize = media.iter().map(|m| m.data.len()).sum();
        if total.saturating_add(data.len()) > MAX_MEDIA {
            return None;
        }
        let name = format!("image{}.{}", media.len() + 1, kind.extension());
        media.push(Media {
            name,
            ext: kind.extension(),
            mime: kind.mime(),
            data,
        });
        Some(media.len() - 1)
    }

    /// A metafile that cannot be drawn: a labelled box that says why.
    fn stand_in(&self, ext: &'static str, why: String) -> Content {
        self.metafiles.set(self.metafiles.get() + 1);
        Content::Metafile(ext, why)
    }

    /// The picture `pib` of `source` as content for `shape` of `w` x `h` EMU.
    fn picture(
        &self,
        shape: &Shape<'_>,
        pib: u32,
        source: &Source<'_>,
        (w, h): (i64, i64),
    ) -> Option<Content> {
        let entry = source.store.entries.get((pib as usize).checked_sub(1)?)?;
        if entry.kind == Some(BlipKind::Pict) {
            return Some(self.stand_in("pict", PICT_WHY.into()));
        }
        let Some(blip) = source
            .store
            .picture(pib, Some(source.delay), &Limits::default())
        else {
            self.skipped.set(self.skipped.get() + 1);
            return None;
        };
        if blip.kind == BlipKind::Pict {
            return Some(self.stand_in(blip.kind.extension(), PICT_WHY.into()));
        }
        if blip.kind.is_metafile() {
            if let Err(e) = metafile::check(&blip.data, &metafile::Limits::default()) {
                return Some(self.stand_in(blip.kind.extension(), e.to_string()));
            }
        }
        let media = self.add_media(blip.kind, blip.data)?;
        let crop = |id| {
            let v = i64::from(shape.props.get(id).unwrap_or(0) as i32);
            (v * 100_000 / 65_536).clamp(0, 100_000)
        };
        Some(Content::Picture {
            media,
            crop: [
                crop(pid::CROP_LEFT),
                crop(pid::CROP_TOP),
                crop(pid::CROP_RIGHT),
                crop(pid::CROP_BOTTOM),
            ],
            sp_pr: to_dml::sp_pr(shape, [0, 0, w, h], &|_| None, true),
        })
    }

    /// The drawings of a floating shape from its `FSPA` bytes: one, or each member of a group
    /// at its place inside the group's rectangle.
    fn floats(
        &self,
        shape: &Shape<'_>,
        fspa: &[u8],
        z: u32,
        slot: usize,
        source: &Source<'_>,
    ) -> Vec<Float> {
        if shape.flags & flags::BACKGROUND != 0 {
            self.skipped.set(self.skipped.get() + 1);
            return Vec::new();
        }
        let at = |o| i64::from(i32_at(fspa, o).unwrap_or(0));
        let (left, top) = (at(4), at(8));
        let w = (at(12) - left).clamp(0, i64::from(u16::MAX));
        let h = (at(16) - top).clamp(0, i64::from(u16::MAX));
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let place = self.place(shape, fspa, z);
        let mut out = Vec::new();
        self.members(
            shape,
            [left, top, w, h],
            &place,
            (slot, 0),
            source,
            &mut out,
        );
        // An aligned group cannot align each member; they keep their offsets in the group.
        if out.len() > 1 {
            for f in &mut out {
                f.place.h_align = None;
                f.place.v_align = None;
            }
        }
        out
    }

    /// Adds the drawings of `shape` laid in `rect` (left, top, width, height in twips),
    /// recursing into groups (`at`: text box slot and group depth).
    fn members(
        &self,
        shape: &Shape<'_>,
        rect: [i64; 4],
        place: &Place,
        (slot, depth): (usize, usize),
        source: &Source<'_>,
        out: &mut Vec<Float>,
    ) {
        // WordArt (`msosptTextPlainText` and its relatives) is not drawn.
        if (136..=175).contains(&shape.shape_type) || depth > MAX_GROUP_DEPTH {
            self.skipped.set(self.skipped.get() + 1);
            return;
        }
        let [left, top, w, h] = rect;
        if !shape.is_group() {
            let mut place = place.clone();
            place.x += left * EMU_TWIP;
            place.y += top * EMU_TWIP;
            if let Some(drawn) = self.shape_drawn(shape, (w * EMU_TWIP, h * EMU_TWIP), slot, source)
            {
                out.push(Float { drawn, place });
            }
            return;
        }
        let [gl, gt, gr, gb] = shape.group_rect.unwrap_or([0, 0, 1, 1]).map(i64::from);
        let (gw, gh) = ((gr - gl).max(1), (gb - gt).max(1));
        for c in &shape.children {
            let Some([cl, ct, cr, cb]) = c.child_anchor.map(|r| r.map(i64::from)) else {
                continue;
            };
            let sub = [
                left + (cl - gl) * w / gw,
                top + (ct - gt) * h / gh,
                ((cr - cl) * w / gw).max(1),
                ((cb - ct) * h / gh).max(1),
            ];
            self.members(c, sub, place, (slot, depth + 1), source, out);
        }
    }

    /// Where a floating shape's `FSPA` puts it and how text wraps; the offsets are added by
    /// [`Art::members`].
    fn place(&self, shape: &Shape<'_>, fspa: &[u8], z: u32) -> Place {
        let bits = u16_at(fspa, 20).unwrap_or(0);
        // The shape's own position properties ([MS-ODRAW] 2.3.4: `posrelh`/`posrelv` 0 margin,
        // 1 page, 2 column or paragraph, 3 character or line) win over the FSPA's `bx`/`by`
        // (0 margin, 1 page, 2 column or paragraph).
        let prop = |id| shape.props.get(id);
        let h_rel = match prop(pid::POS_REL_H).unwrap_or(u32::from((bits >> 1) & 3)) {
            0 => "margin",
            1 => "page",
            3 => "character",
            _ => "column",
        };
        let v_rel = match prop(pid::POS_REL_V).unwrap_or(u32::from((bits >> 3) & 3)) {
            0 => "margin",
            1 => "page",
            3 => "line",
            _ => "paragraph",
        };
        Place {
            x: 0,
            y: 0,
            h_rel,
            v_rel,
            h_align: match prop(pid::POS_H) {
                Some(1) => Some("left"),
                Some(2) => Some("center"),
                Some(3) => Some("right"),
                Some(4) => Some("inside"),
                Some(5) => Some("outside"),
                _ => None,
            },
            v_align: match prop(pid::POS_V) {
                Some(1) => Some("top"),
                Some(2) => Some("center"),
                Some(3) => Some("bottom"),
                Some(4) => Some("inside"),
                Some(5) => Some("outside"),
                _ => None,
            },
            wrap: match (bits >> 5) & 0xF {
                1 => "wrapTopAndBottom",
                3 => "wrapNone",
                4 => "wrapTight",
                5 => "wrapThrough",
                _ => "wrapSquare",
            },
            wrap_text: match (bits >> 9) & 0xF {
                1 => "left",
                2 => "right",
                3 => "largest",
                _ => "bothSides",
            },
            behind: bits & 0x4000 != 0,
            z,
        }
    }

    /// A shape as a picture, text box or plain shape.
    fn shape_drawn(
        &self,
        shape: &Shape<'_>,
        (w, h): (i64, i64),
        slot: usize,
        source: &Source<'_>,
    ) -> Option<Drawn> {
        let txid = (shape.props.get(pid::TXID).unwrap_or(0) >> 16) as usize;
        let rect = [0, 0, w, h];
        let content = match shape.pib() {
            Some(pib) if txid == 0 => self.picture(shape, pib, source, (w, h))?,
            _ if txid > 0 => Content::TextBox {
                sp_pr: to_dml::sp_pr(shape, rect, &|_| None, false),
                body_pr: to_dml::body_pr(&shape.props).replace("a:bodyPr", "wps:bodyPr"),
                story: (txid <= self.boxes[slot].len()).then_some((slot, txid - 1)),
            },
            _ => Content::Shape {
                sp_pr: to_dml::sp_pr(shape, rect, &|_| None, false),
            },
        };
        Some(Drawn {
            name: shape
                .props
                .string(pid::NAME)
                .unwrap_or_else(|| format!("Shape {}", shape.spid)),
            descr: shape.props.string(pid::DESCRIPTION).unwrap_or_default(),
            w,
            h,
            content,
        })
    }

    /// The inline picture at `loc` in the `Data` stream, read once.
    pub fn inline(&self, loc: u32) -> Option<Drawn> {
        if let Some(d) = self.inline.borrow().get(&loc) {
            return d.clone();
        }
        let d = self.read_inline(loc);
        if d.is_none() {
            self.skipped.set(self.skipped.get() + 1);
        }
        self.inline.borrow_mut().insert(loc, d.clone());
        d
    }

    fn read_inline(&self, loc: u32) -> Option<Drawn> {
        let data = &self.data;
        let at = loc as usize;
        let lcb = u32_at(data, at)? as usize;
        let cb_header = u16_at(data, at + 4)? as usize;
        let mm = u16_at(data, at + 6)?;
        // Only shape pictures carry OfficeArt data; older ones are raw metafiles.
        if cb_header != 0x44 || !matches!(mm, 0x64 | 0x66) || lcb < cb_header {
            return None;
        }
        let end = at.checked_add(lcb)?.min(data.len());
        let mut start = at + cb_header;
        if mm == 0x66 {
            start += 1 + usize::from(*data.get(start)?);
        }
        let recs = records::parse(data.get(start..end)?, start, &Limits::default()).ok()?;
        let shape = Shape::read(recs.iter().find(|r| r.rec_type == types::SP_CONTAINER)?)?;
        let rest: Vec<_> = recs
            .iter()
            .filter(|r| r.rec_type != types::SP_CONTAINER)
            .cloned()
            .collect();
        let source = Source {
            store: BlipStore::from_records(&rest),
            delay: &[],
        };
        // Size: the goal size scaled by `mx` and `my` (per mille), else the picture's extent.
        let goal = |o: usize, s: usize| {
            let g = i64::from(i16_at(data, at + o).unwrap_or(0).max(0));
            g * i64::from(u16_at(data, at + s).unwrap_or(1000)) / 1000
        };
        let (mut tw, mut th) = (goal(28, 32), goal(30, 34));
        if tw == 0 || th == 0 {
            tw = i64::from(u16_at(data, at + 8).unwrap_or(0));
            th = i64::from(u16_at(data, at + 10).unwrap_or(0));
        }
        if tw == 0 || th == 0 {
            return None;
        }
        let (w, h) = (tw * EMU_TWIP, th * EMU_TWIP);
        // The container holds this picture's own BSE; `pib` may still count in the document's
        // drawing store, so an index past the local store means its first entry.
        let pib = shape
            .pib()
            .filter(|p| (*p as usize) <= source.store.entries.len())
            .unwrap_or(1);
        let content = self.picture(&shape, pib, &source, (w, h))?;
        Some(Drawn {
            name: shape
                .props
                .string(pid::NAME)
                .unwrap_or_else(|| "Picture".into()),
            descr: shape.props.string(pid::DESCRIPTION).unwrap_or_default(),
            w,
            h,
            content,
        })
    }
}

/// Every shape of a tree by shape id.
fn index<'a, 'b>(s: &'b Shape<'a>, out: &mut HashMap<u32, &'b Shape<'a>>) {
    out.insert(s.spid, s);
    for c in &s.children {
        index(c, out);
    }
}

/// The paragraphs of each text box of a story (`PlcftxbxTxt`), in box order.
fn text_boxes(
    fib: &Fib,
    table: &[u8],
    pair_index: usize,
    kind: &'static str,
    stories: &[Story],
    ctx: &Ctx<'_>,
) -> Vec<Vec<Para>> {
    let Some(story) = stories.iter().find(|s| s.kind == kind) else {
        return Vec::new();
    };
    let (fc, lcb) = fib.pair(pair_index);
    let Ok(plc) = Plc::read(table, fc, lcb, 22, "the text box PLC") else {
        return Vec::new();
    };
    subdoc::texts(&plc, &story.cp)
        .into_iter()
        .map(|r| {
            if r.end > r.start {
                ctx.story(kind, r).unwrap_or_default()
            } else {
                Vec::new()
            }
        })
        .collect()
}
