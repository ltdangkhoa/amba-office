//! The OfficeArt record tree ([MS-ODRAW] 2.2.1, also the record header of [MS-PPT] 2.3.1).

use super::{u16_at, u32_at, Limits, OdrawError};

/// Record types of [MS-ODRAW] used by the readers.
pub mod types {
    #![allow(missing_docs)]
    pub const DGG_CONTAINER: u16 = 0xF000;
    pub const BSTORE_CONTAINER: u16 = 0xF001;
    pub const DG_CONTAINER: u16 = 0xF002;
    pub const SPGR_CONTAINER: u16 = 0xF003;
    pub const SP_CONTAINER: u16 = 0xF004;
    pub const FBSE: u16 = 0xF007;
    pub const FDG: u16 = 0xF008;
    pub const FSPGR: u16 = 0xF009;
    pub const FSP: u16 = 0xF00A;
    pub const FOPT: u16 = 0xF00B;
    pub const CLIENT_TEXTBOX: u16 = 0xF00D;
    pub const CHILD_ANCHOR: u16 = 0xF00F;
    pub const CLIENT_ANCHOR: u16 = 0xF010;
    pub const CLIENT_DATA: u16 = 0xF011;
    pub const BLIP_FIRST: u16 = 0xF018;
    pub const BLIP_LAST: u16 = 0xF117;
    pub const SECONDARY_FOPT: u16 = 0xF121;
    pub const TERTIARY_FOPT: u16 = 0xF122;
}

/// One record: its header fields, its raw bytes (header included) and, for a container, its
/// children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record<'a> {
    /// `recVer`: `0xF` for a container.
    pub ver: u8,
    /// `recInstance`: 12 bits whose meaning depends on the type.
    pub instance: u16,
    /// `recType`.
    pub rec_type: u16,
    /// Offset of the header within the parsed stream (the `base` given to [`parse`] plus the
    /// position in the slice), so a host can map persist offsets to records.
    pub offset: usize,
    /// The header and body bytes, unchanged.
    pub raw: &'a [u8],
    /// Children of a container; empty for an atom.
    pub children: Vec<Record<'a>>,
}

impl<'a> Record<'a> {
    /// The body (the bytes after the 8-byte header).
    pub fn body(&self) -> &'a [u8] {
        self.raw.get(8..).unwrap_or(&[])
    }

    /// Whether the record is a container (`recVer == 0xF`).
    pub fn is_container(&self) -> bool {
        self.ver == 0xF
    }

    /// The first child of type `t`.
    pub fn child(&self, t: u16) -> Option<&Record<'a>> {
        self.children.iter().find(|c| c.rec_type == t)
    }

    /// Every child of type `t`, in order.
    pub fn children_of(&self, t: u16) -> impl Iterator<Item = &Record<'a>> {
        self.children.iter().filter(move |c| c.rec_type == t)
    }

    /// The first descendant (depth-first, this record excluded) of type `t`.
    pub fn find(&self, t: u16) -> Option<&Record<'a>> {
        let mut stack: Vec<&Record<'a>> = self.children.iter().rev().collect();
        while let Some(r) = stack.pop() {
            if r.rec_type == t {
                return Some(r);
            }
            stack.extend(r.children.iter().rev());
        }
        None
    }
}

/// Parses the records in `bytes`. `base` is the offset of `bytes` within its stream (kept in
/// [`Record::offset`]). Containers are parsed recursively up to [`Limits::max_depth`]. A record
/// whose length runs past its container is an error; trailing bytes shorter than a header are
/// ignored.
pub fn parse<'a>(
    bytes: &'a [u8],
    base: usize,
    limits: &Limits,
) -> Result<Vec<Record<'a>>, OdrawError> {
    let mut count = 0usize;
    parse_level(bytes, base, limits, 0, &mut count, None)
}

/// Parses exactly one record at the start of `bytes` (with its children), ignoring what
/// follows it. Used by hosts that locate records by offset (the `.ppt` persist directory).
pub fn parse_one<'a>(
    bytes: &'a [u8],
    base: usize,
    limits: &Limits,
) -> Result<Record<'a>, OdrawError> {
    let len = header_len(bytes)?;
    let mut count = 0usize;
    let mut v = parse_level(&bytes[..len], base, limits, 0, &mut count, None)?;
    v.pop()
        .ok_or_else(|| OdrawError::Corrupt("no record at this offset".into()))
}

/// A record header whose length runs past its container (or past the end of the bytes): its
/// offset (as in [`Record::offset`]) and the body length that fits.
pub type Clamp = (usize, u32);

/// [`parse_one`] for damaged files, read the way Apache POI reads them:
/// - a container whose first child does not fit holds opaque data that only looks like
///   records (PowerPoint 2007 writes such atoms with the container version), so it is kept
///   as a leaf;
/// - any other record whose length runs past its container is cut at the container's end and
///   noted in `clamps`. Its `raw` then ends there while its header still states the old
///   length, so a host patches the header with the clamp before it copies the bytes.
pub fn parse_one_lenient<'a>(
    bytes: &'a [u8],
    base: usize,
    limits: &Limits,
    clamps: &mut Vec<Clamp>,
) -> Result<Record<'a>, OdrawError> {
    parse_one_counted(bytes, base, limits, clamps, &mut 0)
}

/// [`parse_one_lenient`] adding the records it met to `count`, up to the limit.
pub(crate) fn parse_one_counted<'a>(
    bytes: &'a [u8],
    base: usize,
    limits: &Limits,
    clamps: &mut Vec<Clamp>,
    count: &mut usize,
) -> Result<Record<'a>, OdrawError> {
    let mut v = parse_level(bytes, base, limits, 0, count, Some(clamps))?;
    v.pop()
        .ok_or_else(|| OdrawError::Corrupt("no record at this offset".into()))
}

/// The total length (header plus body) of the record at the start of `bytes`.
fn header_len(bytes: &[u8]) -> Result<usize, OdrawError> {
    if bytes.len() < 8 {
        return Err(OdrawError::Corrupt("record header past the end".into()));
    }
    let len = u32_at(bytes, 4) as usize;
    let total = len
        .checked_add(8)
        .filter(|t| *t <= bytes.len())
        .ok_or_else(|| OdrawError::Corrupt(format!("record length {len} past the end")))?;
    Ok(total)
}

fn parse_level<'a>(
    bytes: &'a [u8],
    base: usize,
    limits: &Limits,
    depth: usize,
    count: &mut usize,
    // `Some` for a lenient read (`parse_one_lenient`).
    mut clamps: Option<&mut Vec<Clamp>>,
) -> Result<Vec<Record<'a>>, OdrawError> {
    if depth > limits.max_depth {
        return Err(OdrawError::Limit(format!(
            "containers nested deeper than {}",
            limits.max_depth
        )));
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    while bytes.len().saturating_sub(at) >= 8 {
        *count += 1;
        if *count > limits.max_records {
            return Err(OdrawError::Limit(format!(
                "more than {} records",
                limits.max_records
            )));
        }
        let rest = &bytes[at..];
        let total = match (header_len(rest), clamps.as_deref_mut()) {
            (Ok(total), _) => total,
            (Err(_), Some(c)) => {
                c.push((base + at, (rest.len() - 8) as u32));
                rest.len()
            }
            (Err(e), None) => return Err(e),
        };
        let vi = u16_at(rest, 0);
        let raw = &rest[..total];
        let ver = (vi & 0xF) as u8;
        let body = &raw[8..];
        let opaque = clamps.is_some() && body.len() >= 8 && header_len(body).is_err();
        let children = if ver == 0xF && !opaque {
            let c = clamps.as_deref_mut();
            parse_level(body, base + at + 8, limits, depth + 1, count, c)?
        } else {
            Vec::new()
        };
        out.push(Record {
            ver,
            instance: vi >> 4,
            rec_type: u16_at(rest, 2),
            offset: base + at,
            raw,
            children,
        });
        // A lenient read asks for the one record at the start; what follows is not its own.
        if depth == 0 && clamps.is_some() {
            break;
        }
        at += total;
    }
    Ok(out)
}
