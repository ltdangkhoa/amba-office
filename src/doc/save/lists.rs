//! Lists in a `.doc` save (BIN14). Paragraphs join, leave or change level in a list through
//! `sprmPIlfo` and `sprmPIlvl` ([`super::encode::papx`]). A list the edit defines anew is
//! **appended**: the `numbering.xml` of the twin may only gain `w:abstractNum` and `w:num`
//! elements, every existing one byte for byte as converted. Each new abstract list becomes an
//! `LSTF` and its `LVL`s after the existing ones in `PlfLst`, each new `w:num` an `LFO` (and its
//! `LFOData`, with the start-at overrides) after the existing ones in `PlfLfo`, so existing list ids and override
//! indexes never move. The converter numbers `w:num` by `LFO` (numId = ilfo), so a new numId
//! must be the next `LFO`.
//!
//! A level keeps its start, number format, level text, alignment, suffix and indents. Its
//! font is kept when the file's font table has it; otherwise the level uses the paragraph's
//! font (the bullet characters are Unicode).

use std::collections::HashMap;

use super::{twin, SaveError};
use crate::doc::lists::{level, nfc_code};
use crate::doc::plc::{i32_at, u16_at, u8_at};
use crate::ods::dom::{self, Element};

fn refuse(why: impl Into<String>) -> SaveError {
    SaveError::new(
        "doc_list_unsupported",
        format!("{}; save a .docx copy", why.into()),
    )
}

/// `PlfLst` and `PlfLfo` with the new lists appended, as whole structures.
pub(super) struct Appended {
    /// `PlfLst` followed by every `LVL` (the FIB's `lcb` covers only `PlfLst`).
    pub lst: Vec<u8>,
    pub lst_head: u32,
    pub lfo: Vec<u8>,
}

fn by_attr<'a>(root: &'a Element, name: &str, attr: &str) -> Vec<(String, &'a Element)> {
    root.elements()
        .filter(|e| e.name == name)
        .map(|e| (e.attr(attr).unwrap_or_default().to_string(), e))
        .collect()
}

/// The lists `edited` adds to `base` (both `numbering.xml`, `None` when absent), encoded
/// after the file's own; `None` when it adds none.
pub(super) fn append(
    base: Option<&[u8]>,
    edited: Option<&[u8]>,
    table: &[u8],
    (fc_lst, lcb_lst): (u32, u32),
    (fc_lfo, lcb_lfo): (u32, u32),
    fonts: &[String],
) -> Result<Option<Appended>, SaveError> {
    if base == edited {
        return Ok(None);
    }
    let parse = |b: Option<&[u8]>| -> Result<Element, SaveError> {
        match b {
            Some(b) => dom::parse(b).map_err(|e| refuse(e.to_string())),
            None => Ok(Element::default()),
        }
    };
    let (b, e) = (parse(base)?, parse(edited)?);
    let (b_abs, e_abs) = (
        by_attr(&b, "w:abstractNum", "w:abstractNumId"),
        by_attr(&e, "w:abstractNum", "w:abstractNumId"),
    );
    let (b_num, e_num) = (
        by_attr(&b, "w:num", "w:numId"),
        by_attr(&e, "w:num", "w:numId"),
    );
    let same = |old: &[(String, &Element)], new: &[(String, &Element)]| {
        old.iter().all(|(id, el)| {
            new.iter()
                .any(|(i, n)| i == id && format!("{n:?}") == format!("{el:?}"))
        })
    };
    if !same(&b_abs, &e_abs) || !same(&b_num, &e_num) {
        return Err(refuse(
            "changing an existing list cannot be saved into a .doc yet",
        ));
    }
    if let Some(bad) = e
        .elements()
        .find(|x| x.name != "w:abstractNum" && x.name != "w:num")
        .filter(|x| !b.elements().any(|y| format!("{y:?}") == format!("{x:?}")))
    {
        return Err(refuse(format!(
            "{} cannot be saved into a .doc yet",
            bad.name
        )));
    }

    // The file's lists: their count, ids, and where the LVLs end.
    let base_lst = fc_lst as usize;
    let n_lists = if lcb_lst > 0 {
        (u16_at(table, base_lst).unwrap_or(0) as i16).max(0) as usize
    } else {
        0
    };
    let mut lsids = Vec::with_capacity(n_lists);
    let mut at = base_lst + 2 + n_lists * 28;
    let lvl_start = at;
    for i in 0..n_lists {
        let o = base_lst + 2 + i * 28;
        let (Some(lsid), Some(flags)) = (i32_at(table, o), u8_at(table, o + 26)) else {
            return Err(refuse("the file's list table is damaged"));
        };
        lsids.push(lsid);
        for _ in 0..if flags & 1 != 0 { 1 } else { 9 } {
            at = level(table, at)
                .ok_or_else(|| refuse("the file's list levels are damaged"))?
                .1;
        }
    }
    let n_lfos = if lcb_lfo > 0 {
        i32_at(table, fc_lfo as usize).unwrap_or(0).max(0) as usize
    } else {
        0
    };
    if 4 + n_lfos * 16 > lcb_lfo as usize && n_lfos > 0 {
        return Err(refuse("the file's list overrides are damaged"));
    }

    // New abstract lists, in id order, after the file's.
    let mut new_abs: Vec<&(String, &Element)> = e_abs
        .iter()
        .filter(|(id, _)| !b_abs.iter().any(|(i, _)| i == id))
        .collect();
    new_abs.sort_by_key(|(id, _)| id.parse::<u32>().unwrap_or(u32::MAX));
    let mut lsid_of: HashMap<String, i32> = b_abs
        .iter()
        .filter_map(|(id, _)| {
            let k: usize = id.parse().ok()?;
            Some((id.clone(), *lsids.get(k)?))
        })
        .collect();
    let mut next_lsid = lsids
        .iter()
        .copied()
        .max()
        .unwrap_or(0x1000_0000)
        .wrapping_add(1);
    let mut lstfs = Vec::new();
    let mut lvls = Vec::new();
    for (id, el) in &new_abs {
        while lsids.contains(&next_lsid) || next_lsid == -1 {
            next_lsid = next_lsid.wrapping_add(1);
        }
        lsids.push(next_lsid);
        lsid_of.insert(id.clone(), next_lsid);
        let levels: Vec<&Element> = el.elements().filter(|x| x.name == "w:lvl").collect();
        let simple = match levels.len() {
            1 => true,
            9 => false,
            n => {
                return Err(refuse(format!(
                    "a list of {n} levels cannot be saved into a .doc yet"
                )))
            }
        };
        let mut f = next_lsid.to_le_bytes().to_vec();
        f.extend_from_slice(&0i32.to_le_bytes());
        for _ in 0..9 {
            f.extend_from_slice(&0x0FFFu16.to_le_bytes());
        }
        f.extend_from_slice(&[if simple { 1 } else { 0x10 }, 0]);
        lstfs.extend_from_slice(&f);
        for l in levels {
            lvls.extend_from_slice(&lvl(l, fonts)?);
        }
    }

    // New overrides: numId n + 1 is LFO n.
    let mut new_num: Vec<&(String, &Element)> = e_num
        .iter()
        .filter(|(id, _)| !b_num.iter().any(|(i, _)| i == id))
        .collect();
    new_num.sort_by_key(|(id, _)| id.parse::<u32>().unwrap_or(u32::MAX));
    let mut lfos = Vec::new();
    let mut data = Vec::new();
    for (k, (id, el)) in new_num.iter().enumerate() {
        if id.parse::<usize>().ok() != Some(n_lfos + k + 1) {
            return Err(refuse(format!(
                "list {id} does not follow the file's lists"
            )));
        }
        // Start-at overrides (a numbering restarted at 1) become LFOLVLs in the LFOData.
        let mut levels = Vec::new();
        for x in el.elements().filter(|x| x.name != "w:abstractNumId") {
            let start = x
                .child("w:startOverride")
                .and_then(|s| s.attr("w:val"))
                .and_then(|v| v.parse::<i32>().ok());
            let ilvl = x.attr("w:ilvl").and_then(|v| v.parse::<u8>().ok());
            match (x.name.as_str(), ilvl, start, x.elements().count()) {
                ("w:lvlOverride", Some(l @ 0..=8), Some(v), 1) => {
                    levels.extend_from_slice(&v.to_le_bytes());
                    levels.extend_from_slice(&[l | 0x10, 0, 0, 0]);
                }
                _ => return Err(refuse("this list override cannot be saved into a .doc yet")),
            }
        }
        let abs = el
            .child("w:abstractNumId")
            .and_then(|a| a.attr("w:val"))
            .unwrap_or_default();
        let lsid = *lsid_of
            .get(abs)
            .ok_or_else(|| refuse(format!("list {id} has no definition")))?;
        lfos.extend_from_slice(&lsid.to_le_bytes());
        lfos.extend_from_slice(&[0u8; 8]);
        lfos.extend_from_slice(&[(levels.len() / 8) as u8, 0, 0, 0]);
        data.extend_from_slice(&[0u8; 4]);
        data.extend_from_slice(&levels);
    }
    if new_abs.is_empty() && new_num.is_empty() {
        return Ok(None);
    }

    let count = n_lists + new_abs.len();
    if count > 0x7FFF {
        return Err(refuse("too many lists"));
    }
    let mut lst = (count as u16).to_le_bytes().to_vec();
    let slice = |r: std::ops::Range<usize>| -> &[u8] {
        if r.is_empty() {
            &[]
        } else {
            table.get(r).unwrap_or_default()
        }
    };
    lst.extend_from_slice(slice(base_lst + 2..lvl_start));
    lst.extend_from_slice(&lstfs);
    lst.extend_from_slice(slice(lvl_start..at));
    lst.extend_from_slice(&lvls);
    let lst_head = 2 + 28 * count as u32;

    let mut lfo = ((n_lfos + new_num.len()) as i32).to_le_bytes().to_vec();
    let lfo_at = fc_lfo as usize;
    let (heads, old_data) = if n_lfos > 0 {
        (
            slice(lfo_at + 4..lfo_at + 4 + n_lfos * 16),
            slice(lfo_at + 4 + n_lfos * 16..lfo_at + lcb_lfo as usize),
        )
    } else {
        (&[][..], &[][..])
    };
    lfo.extend_from_slice(heads);
    lfo.extend_from_slice(&lfos);
    lfo.extend_from_slice(old_data);
    lfo.extend_from_slice(&data);
    Ok(Some(Appended { lst, lst_head, lfo }))
}

fn nfc(v: &str) -> Result<u8, SaveError> {
    nfc_code(v).ok_or_else(|| {
        refuse(format!(
            "the number format '{v}' cannot be saved into a .doc yet"
        ))
    })
}

/// One `LVL`: `LVLF`, its paragraph and character sprms, then its level text.
fn lvl(l: &Element, fonts: &[String]) -> Result<Vec<u8>, SaveError> {
    let val = |n: &str| l.child(n).and_then(|e| e.attr("w:val"));
    let mut f = [0u8; 28];
    let start: i32 = val("w:start").and_then(|v| v.parse().ok()).unwrap_or(1);
    f[0..4].copy_from_slice(&start.to_le_bytes());
    f[4] = nfc(val("w:numFmt").unwrap_or("decimal"))?;
    f[5] = match val("w:lvlJc") {
        Some("center") => 1,
        Some("right" | "end") => 2,
        _ => 0,
    };
    // The level text: "%n" is the number of level n (stored as the unit n - 1).
    let mut text: Vec<u16> = Vec::new();
    let mut chars = val("w:lvlText").unwrap_or_default().chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek().and_then(|d| d.to_digit(10))) {
            ('%', Some(d @ 1..=9)) => {
                chars.next();
                if f[6..15].iter().filter(|p| **p != 0).count() < 9 {
                    let k = f[6..15].iter().position(|p| *p == 0).unwrap_or(8);
                    f[6 + k] = (text.len() + 1).min(255) as u8;
                }
                text.push(d as u16 - 1);
            }
            _ => {
                let mut b = [0u16; 2];
                text.extend_from_slice(c.encode_utf16(&mut b));
            }
        }
    }
    f[15] = match val("w:suff") {
        Some("space") => 1,
        Some("nothing") => 2,
        _ => 0,
    };
    let mut papx = Vec::new();
    if let Some(ppr) = l.child("w:pPr") {
        let (p, _) = twin::para_props(Some(ppr));
        for (v, ops) in [(p.left, [0x840Fu16, 0x845E]), (p.first, [0x8411, 0x8460])] {
            if let Some(v) = v {
                let v = i16::try_from(v).map_err(|_| refuse("a list indent out of range"))?;
                for op in ops {
                    papx.extend_from_slice(&op.to_le_bytes());
                    papx.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
    }
    let mut chpx = Vec::new();
    let font = l
        .child("w:rPr")
        .and_then(|r| r.child("w:rFonts"))
        .and_then(|f| f.attr("w:ascii"))
        .and_then(|name| fonts.iter().position(|f| f == name));
    if let Some(i) = font {
        for op in [0x4A4Fu16, 0x4A50, 0x4A51] {
            chpx.extend_from_slice(&op.to_le_bytes());
            chpx.extend_from_slice(&(i as u16).to_le_bytes());
        }
    }
    f[24] = chpx.len() as u8;
    f[25] = papx.len() as u8;
    let mut out = f.to_vec();
    out.extend_from_slice(&papx);
    out.extend_from_slice(&chpx);
    out.extend_from_slice(&(text.len() as u16).to_le_bytes());
    for u in &text {
        out.extend_from_slice(&u.to_le_bytes());
    }
    Ok(out)
}

/// Whether `new` keeps every list of `old` byte for byte (the ledger check of the gate).
pub(super) fn kept(
    old: &[u8],
    (ol, ll): (u32, u32),
    (of, lf): (u32, u32),
    new: &[u8],
    (nl, nll): (u32, u32),
    (nf, nlf): (u32, u32),
) -> bool {
    let get = |t: &[u8], at: u32, n: usize| t.get(at as usize..at as usize + n).map(|s| s.to_vec());
    let lists_ok = ll == 0
        || (nll >= ll && get(old, ol + 2, ll as usize - 2) == get(new, nl + 2, ll as usize - 2));
    let n_old = if lf > 0 {
        i32_at(old, of as usize).unwrap_or(0).max(0) as usize
    } else {
        0
    };
    let lfos_ok =
        lf == 0 || (nlf >= lf && get(old, of + 4, n_old * 16) == get(new, nf + 4, n_old * 16));
    lists_ok && lfos_ok
}
