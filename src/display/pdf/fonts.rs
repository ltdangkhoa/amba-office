//! Font embedding for PDF output: one Type 0 font (Identity-H) per face and `wght`, with a
//! subset font program, a width array and a ToUnicode CMap built from the glyph runs' source
//! text. TrueType (`glyf`) faces become `CIDFontType2` with a `FontFile2` subset; faces with
//! CID-keyed CFF outlines (the macOS CJK system faces: Hiragino, Apple SD Gothic Neo)
//! become `CIDFontType0` with a bare CFF subset in `FontFile3` (`CIDFontType0C`). A face
//! inside a collection (`.ttc`) is subset on its own, by its index.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Write as _;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use rustybuzz::ttf_parser;
use sha2::{Digest, Sha256};
use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

use super::write_num;
use crate::display::DisplayError;
use crate::text::{FaceId, FontLibrary};

/// How far ahead in the source text a glyph's characters are searched for.
const LOOKAHEAD: usize = 16;

/// How the glyphs of a face reach the page.
pub(super) enum Kind<'a> {
    /// Real text: a TrueType or CID-keyed CFF font program (the library's bytes, or a static
    /// instance of a variable face at a `wght`), subset when the document is finished.
    Embedded {
        data: Cow<'a, [u8]>,
        index: u32,
        /// CFF outlines (`CIDFontType0C`) rather than TrueType.
        cff: bool,
    },
    /// Filled glyph outlines (faces whose outlines are not TrueType `glyf`, or whose
    /// instancing failed); the run's text goes into an `/ActualText` span.
    Outlines(Box<rustybuzz::Face<'a>>),
}

/// One face (at one `wght`) used by the document.
pub(super) struct FontRes<'a> {
    /// Resource name number: `/F{n}`.
    pub n: usize,
    pub kind: Kind<'a>,
    pub upem: f32,
    pub num_glyphs: u16,
    /// CID → glyph id in `data`; CID 0 is `.notdef`.
    gids: Vec<u16>,
    /// (glyph id, text) → CID: a glyph gets one CID per text it stands for, so the ToUnicode
    /// map never has to choose between two texts of one glyph.
    cid_of: HashMap<(u16, Option<String>), u16>,
    /// Width of each CID in 1/1000 em, as written to `/W` (rounded to 0.001).
    pub widths: Vec<f32>,
    /// ToUnicode string of each CID (`None`: not mapped; `Some("")`: a mark whose characters
    /// went to its base glyph's CID).
    to_unicode: Vec<Option<String>>,
    /// Distinct glyph ids in first-use order, `.notdef` first: the subset's glyph order.
    order: Vec<u16>,
    order_of: HashMap<u16, u16>,
    /// Glyph id → characters the face's cmap maps to it, sorted.
    reverse: HashMap<u16, Vec<char>>,
    advances: Vec<u16>,
    ps_name: String,
    descriptor: Descriptor,
}

/// What copying a run's glyphs through the ToUnicode map gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CopyOut {
    /// Exactly the run's text.
    Exact,
    /// The run's text up to normalisation (for example a source in NFD whose glyphs
    /// copy as composed letters).
    Equivalent,
    /// Something else, or a glyph has no mapping.
    Wrong,
}

#[derive(Clone, Copy, Default)]
struct Descriptor {
    ascent: f32,
    descent: f32,
    cap_height: f32,
    bbox: [f32; 4],
    italic_angle: f32,
    italic: bool,
    mono: bool,
}

impl<'a> FontRes<'a> {
    /// Loads face `face` at `wght`; `None` when the library has no such face.
    pub fn load(
        fonts: &'a FontLibrary,
        face: FaceId,
        wght: Option<f32>,
        n: usize,
    ) -> Option<FontRes<'a>> {
        let (data, index) = fonts.face_data(face)?;
        let parsed = ttf_parser::Face::parse(data, index).ok()?;
        let variable = parsed.is_variable()
            && parsed
                .variation_axes()
                .into_iter()
                .any(|a| a.tag == ttf_parser::Tag::from_bytes(b"wght"));
        let glyf = parsed.tables().glyf.is_some();
        let cff = !glyf && parsed.tables().cff.is_some() && cid_keyed_cff(data, index);
        let kind = match (glyf, wght.filter(|_| variable)) {
            (true, None) => Some(Kind::Embedded {
                data: Cow::Borrowed(data),
                index,
                cff: false,
            }),
            (true, Some(w)) => instance(data, index, w).map(|d| Kind::Embedded {
                data: Cow::Owned(d),
                index: 0,
                cff: false,
            }),
            (false, _) if cff && !variable => Some(Kind::Embedded {
                data: Cow::Borrowed(data),
                index,
                cff: true,
            }),
            (false, _) => None,
        };
        let kind = match kind {
            Some(k) => k,
            None => Kind::Outlines(Box::new(fonts.face(face, wght)?)),
        };
        let mut res = FontRes {
            n,
            kind,
            upem: 1000.0,
            num_glyphs: 0,
            gids: Vec::new(),
            cid_of: HashMap::new(),
            widths: Vec::new(),
            to_unicode: Vec::new(),
            order: Vec::new(),
            order_of: HashMap::new(),
            reverse: HashMap::new(),
            advances: Vec::new(),
            ps_name: String::new(),
            descriptor: Descriptor::default(),
        };
        let kind = std::mem::replace(
            &mut res.kind,
            Kind::Embedded {
                data: Cow::Borrowed(&[]),
                index: 0,
                cff: false,
            },
        );
        match &kind {
            Kind::Embedded { data, index, .. } => {
                let f = ttf_parser::Face::parse(data, *index).ok()?;
                res.read_face(&f);
            }
            Kind::Outlines(f) => {
                let f: &ttf_parser::Face<'_> = f;
                res.upem = f.units_per_em().max(1) as f32;
                res.num_glyphs = f.number_of_glyphs();
            }
        }
        res.kind = kind;
        if res.ps_name.is_empty() {
            // No Unicode PostScript name (some macOS faces): the family name stands in.
            res.ps_name = fonts
                .face_info(face)
                .map(|i| {
                    i.family
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .take(60)
                        .collect()
                })
                .filter(|n: &String| !n.is_empty())
                .unwrap_or_else(|| format!("Font{n}"));
        }
        if let Some(w) = wght.filter(|_| variable) {
            res.ps_name.push_str(&format!("-wght{}", w.round() as i32));
        }
        res.cid(0, None);
        Some(res)
    }

    fn read_face(&mut self, f: &ttf_parser::Face<'_>) {
        self.upem = f.units_per_em().max(1) as f32;
        self.num_glyphs = f.number_of_glyphs();
        self.advances = (0..self.num_glyphs)
            .map(|g| f.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0))
            .collect();
        if let Some(cmap) = f.tables().cmap {
            for sub in cmap.subtables.into_iter().filter(|s| s.is_unicode()) {
                sub.codepoints(|cp| {
                    if let (Some(c), Some(g)) = (char::from_u32(cp), sub.glyph_index(cp)) {
                        let v = self.reverse.entry(g.0).or_default();
                        if !v.contains(&c) {
                            v.push(c);
                        }
                    }
                });
            }
            for v in self.reverse.values_mut() {
                v.sort_unstable();
            }
        }
        let name = f
            .names()
            .into_iter()
            .filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
            .find_map(|n| n.to_string())
            .unwrap_or_default();
        self.ps_name = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(60)
            .collect();
        let k = 1000.0 / self.upem;
        let bb = f.global_bounding_box();
        self.descriptor = Descriptor {
            ascent: f.ascender() as f32 * k,
            descent: f.descender() as f32 * k,
            cap_height: f.capital_height().unwrap_or(f.ascender()) as f32 * k,
            bbox: [
                bb.x_min as f32 * k,
                bb.y_min as f32 * k,
                bb.x_max as f32 * k,
                bb.y_max as f32 * k,
            ],
            italic_angle: f.italic_angle().unwrap_or(0.0),
            italic: f.is_italic(),
            mono: f.is_monospaced(),
        };
    }

    /// The CID showing glyph `gid` that copies as `text`, assigned on first use (embedded
    /// fonts only). When all 65 535 CIDs are taken, an existing CID of the glyph is reused.
    pub fn cid(&mut self, gid: u16, text: Option<&str>) -> u16 {
        let key = (gid, text.map(str::to_owned));
        if let Some(c) = self.cid_of.get(&key) {
            return *c;
        }
        if self.gids.len() >= u16::MAX as usize {
            return self.gids.iter().position(|g| *g == gid).unwrap_or(0) as u16;
        }
        let cid = self.gids.len() as u16;
        self.gids.push(gid);
        if !self.order_of.contains_key(&gid) {
            self.order_of.insert(gid, self.order.len() as u16);
            self.order.push(gid);
        }
        let adv = self.advances.get(gid as usize).copied().unwrap_or(0) as f32;
        self.widths
            .push((adv * 1000.0 / self.upem * 1000.0).round() / 1000.0);
        self.to_unicode.push(key.1.clone());
        self.cid_of.insert(key, cid);
        cid
    }

    /// The parsed font program of an embedded face (outlines as the PDF viewer draws them).
    pub fn embedded_face(&self) -> Option<ttf_parser::Face<'_>> {
        match &self.kind {
            Kind::Embedded { data, index, .. } => ttf_parser::Face::parse(data, *index).ok(),
            Kind::Outlines(_) => None,
        }
    }

    /// The characters `gid` maps from in the face's cmap.
    pub fn chars_of(&self, gid: u16) -> &[char] {
        self.reverse.get(&gid).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Writes the Type 0 font and its descendants into `doc`, at `id`.
    pub fn write(&self, doc: &mut Document, id: ObjectId) -> Result<(), DisplayError> {
        let Kind::Embedded { data, index, cff } = &self.kind else {
            return Ok(());
        };
        // CID → glyph id in the embedded program: the subset keeps the distinct glyphs in
        // first-use order; the whole face (when subsetting fails) keeps its own ids. A CFF
        // subset holds one glyph per CID (a glyph shown with two texts is copied), with an
        // identity charset, so CID n is glyph n.
        let (program, cid_gids): (Vec<u8>, Vec<u16>) = if *cff {
            match cff_subset(data, *index, &self.gids) {
                Some(p) => (p, (0..self.gids.len() as u16).collect()),
                None => {
                    return Err(DisplayError::Render(format!(
                        "cannot embed font {}",
                        self.ps_name
                    )))
                }
            }
        } else {
            match subset(data, *index, &self.order) {
                Some(p) => (p, self.gids.iter().map(|g| self.order_of[g]).collect()),
                None if *index == 0 && !data.starts_with(b"ttcf") => {
                    (data.to_vec(), self.gids.clone())
                }
                None => {
                    return Err(DisplayError::Render(format!(
                        "cannot embed font {}",
                        self.ps_name
                    )))
                }
            }
        };
        let identity = cid_gids
            .iter()
            .enumerate()
            .all(|(cid, g)| cid == *g as usize);
        let mut hasher = Sha256::new();
        hasher.update(self.ps_name.as_bytes());
        for g in &self.gids {
            hasher.update(g.to_be_bytes());
        }
        let digest = hasher.finalize();
        let tag: String = digest
            .iter()
            .take(6)
            .map(|b| (b'A' + b % 26) as char)
            .collect();
        let base = format!("{tag}+{}", self.ps_name);

        let mut file = if *cff {
            Stream::new(dictionary! { "Subtype" => "CIDFontType0C" }, program)
        } else {
            Stream::new(dictionary! { "Length1" => program.len() as i64 }, program)
        };
        let _ = file.compress();
        let file_id = doc.add_object(file);
        let d = &self.descriptor;
        let mut flags = 4i64; // symbolic: glyphs are selected by CID, not by a standard encoding
        if d.mono {
            flags |= 1;
        }
        if d.italic {
            flags |= 64;
        }
        let descriptor_id = doc.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => Object::Name(base.clone().into_bytes()),
            "Flags" => flags,
            "FontBBox" => d.bbox.iter().map(|v| real(*v)).collect::<Vec<Object>>(),
            "ItalicAngle" => real(d.italic_angle),
            "Ascent" => real(d.ascent),
            "Descent" => real(d.descent),
            "CapHeight" => real(d.cap_height),
            "StemV" => 80,
        });
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(descriptor_id) {
            d.set(if *cff { "FontFile3" } else { "FontFile2" }, file_id);
        }
        let mut w = Vec::new();
        let mut cid = 0;
        while cid < self.widths.len() {
            let start = cid;
            let mut group = Vec::new();
            while cid < self.widths.len() && group.len() < 512 {
                group.push(real(self.widths[cid]));
                cid += 1;
            }
            w.push(Object::Integer(start as i64));
            w.push(Object::Array(group));
        }
        let cid_to_gid: Object = if identity {
            Object::Name(b"Identity".to_vec())
        } else {
            let map: Vec<u8> = cid_gids.iter().flat_map(|g| g.to_be_bytes()).collect();
            let mut s = Stream::new(dictionary! {}, map);
            let _ = s.compress();
            doc.add_object(s).into()
        };
        let mut cid_font = dictionary! {
            "Type" => "Font",
            "Subtype" => if *cff { "CIDFontType0" } else { "CIDFontType2" },
            "BaseFont" => Object::Name(base.clone().into_bytes()),
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
            "FontDescriptor" => descriptor_id,
            "DW" => 0,
            "W" => w,
        };
        if !*cff {
            cid_font.set("CIDToGIDMap", cid_to_gid);
        }
        let cid_font = doc.add_object(cid_font);
        let mut cmap = Stream::new(dictionary! {}, self.to_unicode_cmap());
        let _ = cmap.compress();
        let cmap_id = doc.add_object(cmap);
        doc.set_object(
            id,
            dictionary! {
                "Type" => "Font",
                "Subtype" => "Type0",
                "BaseFont" => Object::Name(base.into_bytes()),
                "Encoding" => "Identity-H",
                "DescendantFonts" => vec![Object::Reference(cid_font)],
                "ToUnicode" => cmap_id,
            },
        );
        Ok(())
    }

    /// The ToUnicode CMap: two-byte codes (the CIDs) to UTF-16BE strings.
    fn to_unicode_cmap(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(
            b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
              /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
              /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
              1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let entries: Vec<(usize, &String)> = self
            .to_unicode
            .iter()
            .enumerate()
            .filter_map(|(cid, s)| s.as_ref().filter(|s| !s.is_empty()).map(|s| (cid, s)))
            .collect();
        for chunk in entries.chunks(100) {
            let _ = writeln!(out, "{} beginbfchar", chunk.len());
            for (cid, s) in chunk {
                let _ = write!(out, "<{cid:04X}> <");
                for u in s.encode_utf16() {
                    let _ = write!(out, "{u:04X}");
                }
                out.extend_from_slice(b">\n");
            }
            out.extend_from_slice(b"endbfchar\n");
        }
        out.extend_from_slice(
            b"endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n",
        );
        out
    }
}

/// A PDF real rounded to 0.001.
fn real(v: f32) -> Object {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() && r.abs() < 1e9 {
        Object::Integer(r as i64)
    } else {
        Object::Real(r)
    }
}

/// A static instance of a variable TrueType face at `wght` (other axes at their defaults).
fn instance(data: &[u8], index: u32, wght: f32) -> Option<Vec<u8>> {
    use allsorts::binary::read::ReadScope;
    use allsorts::font_data::FontData;
    use allsorts::tables::variable_fonts::fvar::FvarTable;
    use allsorts::tables::{Fixed, FontTableProvider};
    use allsorts::tag;

    let font = ReadScope::new(data).read::<FontData<'_>>().ok()?;
    let provider = font.table_provider(index as usize).ok()?;
    let fvar_data = provider.read_table_data(tag::FVAR).ok()?;
    let fvar = ReadScope::new(&fvar_data).read::<FvarTable<'_>>().ok()?;
    let coords: Vec<Fixed> = fvar
        .axes()
        .map(|axis| {
            if axis.axis_tag == tag::WGHT {
                Fixed::from(wght)
            } else {
                axis.default_value
            }
        })
        .collect();
    allsorts::variations::instance(&provider, &coords)
        .ok()
        .map(|(bytes, _)| bytes)
}

/// A TrueType subset holding `gids` in order (new glyph id = index), plus the components of
/// composite glyphs after them.
fn subset(data: &[u8], index: u32, gids: &[u16]) -> Option<Vec<u8>> {
    use allsorts::binary::read::ReadScope;
    use allsorts::font_data::FontData;
    use allsorts::subset::{subset, CmapTarget, SubsetProfile};

    let font = ReadScope::new(data).read::<FontData<'_>>().ok()?;
    let provider = font.table_provider(index as usize).ok()?;
    subset(
        &provider,
        gids,
        &SubsetProfile::Pdf,
        CmapTarget::Unrestricted,
    )
    .ok()
}

/// Whether face `index` of `data` has a single-font, CID-keyed `CFF ` table (what
/// [`cff_subset`] embeds; other CFF faces are drawn as outlines).
fn cid_keyed_cff(data: &[u8], index: u32) -> bool {
    use allsorts::binary::read::ReadScope;
    use allsorts::cff::CFF;
    use allsorts::font_data::FontData;
    use allsorts::tables::FontTableProvider;
    use allsorts::tag;

    let Ok(font) = ReadScope::new(data).read::<FontData<'_>>() else {
        return false;
    };
    let Ok(provider) = font.table_provider(index as usize) else {
        return false;
    };
    let Ok(table) = provider.read_table_data(tag::CFF) else {
        return false;
    };
    let Ok(cff) = ReadScope::new(&table).read::<CFF<'_>>() else {
        return false;
    };
    cff.name_index.len() == 1 && cff.fonts.len() == 1 && cff.fonts[0].is_cid_keyed()
}

/// A bare CID-keyed CFF table holding `gids` in order (repeats allowed), with an identity
/// charset (glyph n has CID n), for a `CIDFontType0C` font file.
fn cff_subset(data: &[u8], index: u32, gids: &[u16]) -> Option<Vec<u8>> {
    use allsorts::binary::read::{ReadArrayCow, ReadScope};
    use allsorts::binary::write::{WriteBinary, WriteBuffer};
    use allsorts::cff::{Charset, CustomCharset, CFF};
    use allsorts::font_data::FontData;
    use allsorts::tables::FontTableProvider;
    use allsorts::tag;

    let font = ReadScope::new(data).read::<FontData<'_>>().ok()?;
    let provider = font.table_provider(index as usize).ok()?;
    let table = provider.read_table_data(tag::CFF).ok()?;
    let cff = ReadScope::new(&table).read::<CFF<'_>>().ok()?;
    if cff.name_index.len() != 1 || cff.fonts.len() != 1 || !cff.fonts[0].is_cid_keyed() {
        return None;
    }
    if gids.first() != Some(&0) {
        return None;
    }
    let mut out: CFF<'_> = cff.subset(gids, true).ok()?.into();
    out.fonts[0].charset = Charset::Custom(CustomCharset::Format0 {
        glyphs: ReadArrayCow::Owned((1..gids.len() as u16).collect()),
    });
    let mut buffer = WriteBuffer::new();
    CFF::write(&mut buffer, &out).ok()?;
    Some(buffer.into_inner())
}

/// Splits a run's source text over its glyphs (left to right), for the ToUnicode map.
///
/// Glyph runs carry no cluster map, so the text is aligned with the glyphs through the
/// face's cmap, in canonical decomposition (NFD): a glyph the cmap maps from a character
/// takes that character's decomposition where it occurs next in the text (so a precomposed
/// `ế` and a base letter followed by mark glyphs both match). Characters skipped on the way
/// go to the preceding glyphs no cmap entry matched (ligatures, stacked-mark glyphs such as
/// circumflex-plus-acute); a glyph that matched nothing and received nothing gets `None`.
///
/// Then the characters of a glyph that holds only combining marks (`ị` drawn as `i` plus a
/// separate dot below) move to the nearest earlier glyph holding a base character, and the
/// mark glyph keeps `Some("")`: copying gives the composed letter, and text extractors that
/// insert a space where a positioned mark leaves a gap have no character to separate.
///
/// Returns the strings in NFC, and whether every character found a glyph.
pub(super) fn align(
    text: &str,
    gids: &[u16],
    chars_of: impl Fn(u16) -> Vec<char>,
) -> (Vec<Option<String>>, bool) {
    let t: Vec<char> = text.nfd().collect();
    let mut out: Vec<String> = vec![String::new(); gids.len()];
    let mut p = 0;
    let mut pending: Vec<usize> = Vec::new();
    let mut complete = true;
    for (i, &g) in gids.iter().enumerate() {
        let mut cands: Vec<Vec<char>> = chars_of(g)
            .into_iter()
            .map(|c| c.to_string().nfd().collect())
            .collect();
        cands.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let end = (p + LOOKAHEAD).min(t.len());
        let hit = (p..=end).find_map(|q| {
            cands
                .iter()
                .find(|c| !c.is_empty() && t[q..].starts_with(c))
                .map(|c| (q, c.len()))
        });
        match hit {
            Some((q, len)) => {
                if q > p {
                    match pending.first() {
                        Some(&j) => out[j].extend(&t[p..q]),
                        None => complete = false,
                    }
                }
                pending.clear();
                out[i].extend(&t[q..q + len]);
                p = q + len;
            }
            None => pending.push(i),
        }
    }
    if p < t.len() {
        match pending.first() {
            Some(&j) => out[j].extend(&t[p..]),
            None => complete = false,
        }
    }
    let mut strings: Vec<Option<String>> = out
        .into_iter()
        .map(|s| (!s.is_empty()).then_some(s))
        .collect();
    let is_mark = |c: char| canonical_combining_class(c) != 0;
    let mut base: Option<usize> = None;
    for i in 0..strings.len() {
        let Some(s) = strings[i].as_ref() else {
            continue;
        };
        match base {
            Some(b) if s.chars().all(is_mark) => {
                let marks = std::mem::take(strings[i].as_mut().expect("checked above"));
                strings[b]
                    .as_mut()
                    .expect("a base has text")
                    .push_str(&marks);
            }
            _ if !s.chars().all(is_mark) => base = Some(i),
            _ => {}
        }
    }
    let strings = strings
        .into_iter()
        .map(|s| s.map(|s| s.nfc().collect::<String>()))
        .collect();
    (strings, complete)
}

/// Writes the PDF path of glyph `gid`'s outline (font units, y up) into `out`.
pub(super) fn outline(face: &ttf_parser::Face<'_>, gid: u16, out: &mut Vec<u8>) -> bool {
    let mut sink = OutlineSink {
        out,
        cur: (0.0, 0.0),
    };
    face.outline_glyph(ttf_parser::GlyphId(gid), &mut sink)
        .is_some()
}

struct OutlineSink<'o> {
    out: &'o mut Vec<u8>,
    cur: (f32, f32),
}

impl OutlineSink<'_> {
    fn pts(&mut self, pts: &[f32], op: &[u8]) {
        for v in pts {
            write_num(self.out, *v);
            self.out.push(b' ');
        }
        self.out.extend_from_slice(op);
        self.out.push(b'\n');
    }
}

impl ttf_parser::OutlineBuilder for OutlineSink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pts(&[x, y], b"m");
        self.cur = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pts(&[x, y], b"l");
        self.cur = (x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.cur;
        let c1 = (x0 + 2.0 / 3.0 * (x1 - x0), y0 + 2.0 / 3.0 * (y1 - y0));
        let c2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
        self.pts(&[c1.0, c1.1, c2.0, c2.1, x, y], b"c");
        self.cur = (x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pts(&[x1, y1, x2, y2, x, y], b"c");
        self.cur = (x, y);
    }
    fn close(&mut self) {
        // ttf-parser closes each contour; the PDF `h` returns to its start.
        self.out.extend_from_slice(b"h\n");
    }
}

#[cfg(test)]
mod tests {
    use super::align;

    /// A toy cmap: glyph 1 'e', 2 'ế' (precomposed), 3 U+0302, 4 U+0301, 5 'f', 6 'i';
    /// glyph 9 (a stacked circumflex-acute, or an "fi" ligature) has no cmap entry.
    fn chars(g: u16) -> Vec<char> {
        match g {
            1 => vec!['e'],
            2 => vec!['ế'],
            3 => vec!['\u{302}'],
            4 => vec!['\u{301}'],
            5 => vec!['f'],
            6 => vec!['i'],
            _ => vec![],
        }
    }

    fn strings(v: &[Option<String>]) -> Vec<&str> {
        v.iter().map(|s| s.as_deref().unwrap_or("-")).collect()
    }

    #[test]
    fn precomposed_and_decomposed_glyphs_match() {
        let (s, ok) = align("ế", &[2], chars);
        assert!(ok);
        assert_eq!(strings(&s), ["ế"]);
        let (s, ok) = align("ế", &[1, 3, 4], chars);
        assert!(ok);
        // Mark glyphs give their characters to the base glyph and copy as nothing.
        assert_eq!(strings(&s), ["ế", "", ""]);
    }

    #[test]
    fn unmapped_glyphs_take_the_characters_they_cover() {
        // Base glyph, then one stacked-mark glyph for both marks.
        let (s, ok) = align("ếf", &[1, 9, 5], chars);
        assert!(ok);
        assert_eq!(strings(&s), ["ế", "", "f"]);
        // A ligature at the end of the run.
        let (s, ok) = align("efi", &[1, 9], chars);
        assert!(ok);
        assert_eq!(strings(&s), ["e", "fi"]);
        // Characters no glyph accounts for make the alignment incomplete.
        let (s, ok) = align("efe", &[1, 1], chars);
        assert!(!ok);
        assert_eq!(strings(&s), ["e", "e"]);
        // A glyph with nothing to take gets no string.
        let (s, ok) = align("e", &[1, 9], chars);
        assert!(ok);
        assert_eq!(strings(&s), ["e", "-"]);
    }
}
