//! Formatted disk pages ([MS-DOC] 2.9.44 `ChpxFkp`, 2.9.175 `PapxFkp`): 512-byte pages in
//! `WordDocument` that give character and paragraph properties to ranges of stream offsets
//! (FCs). The table-stream `PlcBteChpx` / `PlcBtePapx` list the pages.

use super::plc::{u16_at, u32_at, u8_at, Plc};
use super::DocError;

const PAGE: usize = 512;

/// Properties of the stream bytes `fc..fc_end`.
#[derive(Debug, Clone)]
pub(super) struct Run {
    pub fc: u32,
    pub fc_end: u32,
    /// Paragraph style (PAPX only).
    pub istd: u16,
    pub grpprl: Vec<u8>,
}

/// Runs sorted by FC, with a lookup by FC.
pub(super) struct Runs(Vec<Run>);

impl Runs {
    /// Index of the run that holds `fc`.
    pub fn find(&self, fc: u32) -> Option<usize> {
        let i = self.0.partition_point(|r| r.fc <= fc).checked_sub(1)?;
        (fc < self.0[i].fc_end).then_some(i)
    }

    pub fn get(&self, i: usize) -> &Run {
        &self.0[i]
    }
}

fn pages<'a>(
    wd: &'a [u8],
    table: &[u8],
    (fc, lcb): (u32, u32),
    what: &str,
) -> Result<Vec<&'a [u8]>, DocError> {
    let plc = Plc::read(table, fc, lcb, 4, what)?;
    if plc.len() > wd.len() / PAGE + 1 {
        return Err(DocError::Corrupt(format!(
            "{what} lists more pages than the stream holds"
        )));
    }
    let mut out = Vec::with_capacity(plc.len());
    for i in 0..plc.len() {
        let pn = (u32_at(plc.data(i), 0).unwrap_or(0) & 0x003F_FFFF) as usize;
        out.push(super::plc::slice(
            wd,
            pn * PAGE,
            PAGE,
            "a formatted disk page",
        )?);
    }
    Ok(out)
}

/// Character runs from every CHPX page.
pub(super) fn chpx_runs(wd: &[u8], table: &[u8], pair: (u32, u32)) -> Result<Runs, DocError> {
    let mut runs = Vec::new();
    for page in pages(wd, table, pair, "the PlcBteChpx")? {
        let crun = page[PAGE - 1] as usize;
        for i in 0..crun {
            let (Some(fc), Some(fc_end)) = (u32_at(page, i * 4), u32_at(page, i * 4 + 4)) else {
                break;
            };
            let at = 2 * u8_at(page, (crun + 1) * 4 + i).unwrap_or(0) as usize;
            let grpprl = if at == 0 {
                Vec::new()
            } else {
                let cb = u8_at(page, at).unwrap_or(0) as usize;
                page.get(at + 1..(at + 1 + cb).min(PAGE - 1))
                    .unwrap_or(&[])
                    .to_vec()
            };
            if fc_end > fc {
                runs.push(Run {
                    fc,
                    fc_end,
                    istd: 0,
                    grpprl,
                });
            }
        }
    }
    runs.sort_by_key(|r| r.fc);
    Ok(Runs(runs))
}

/// Paragraph runs from every PAPX page.
pub(super) fn papx_runs(wd: &[u8], table: &[u8], pair: (u32, u32)) -> Result<Runs, DocError> {
    let mut runs = Vec::new();
    for page in pages(wd, table, pair, "the PlcBtePapx")? {
        let cpara = page[PAGE - 1] as usize;
        for i in 0..cpara {
            let (Some(fc), Some(fc_end)) = (u32_at(page, i * 4), u32_at(page, i * 4 + 4)) else {
                break;
            };
            // BxPap: bOffset (1 byte) + PHE (12 bytes).
            let at = 2 * u8_at(page, (cpara + 1) * 4 + i * 13).unwrap_or(0) as usize;
            let (istd, grpprl) = if at == 0 {
                (0, Vec::new())
            } else {
                papx(page, at)
            };
            if fc_end > fc {
                runs.push(Run {
                    fc,
                    fc_end,
                    istd,
                    grpprl,
                });
            }
        }
    }
    runs.sort_by_key(|r| r.fc);
    Ok(Runs(runs))
}

/// `PapxInFkp`: `cb`, or 0 and a second `cb'`, then the style and the sprms.
fn papx(page: &[u8], at: usize) -> (u16, Vec<u8>) {
    let cb = u8_at(page, at).unwrap_or(0) as usize;
    let (start, len) = if cb == 0 {
        (at + 2, 2 * u8_at(page, at + 1).unwrap_or(0) as usize)
    } else {
        (at + 1, 2 * cb - 1)
    };
    let bytes = page.get(start..(start + len).min(PAGE - 1)).unwrap_or(&[]);
    let istd = u16_at(bytes, 0).unwrap_or(0);
    (istd, bytes.get(2..).unwrap_or(&[]).to_vec())
}
