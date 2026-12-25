//! The edited sheet of a row or column step ([`super::apply`]): the records it may keep
//! or move, its cells and formulas after the edit, and the objects that follow it.

use super::*;

/// Opaque records of the edited sheet a row or column edit can keep or move: sheet
/// protection, the autofilter and its filters, conditional formats and validations (their
/// ranges move, [`ranges`]), hyperlinks, cell metadata and phonetic settings.
pub(super) fn movable_record(t: u16) -> bool {
    SAFE_OPAQUE.contains(&t)
        || NO_REFS.contains(&t)
        || matches!(
            t,
            PROTECTION
                | HLINK
                | DVAL
                | DVALS_END
                | VALIDATIONS
                | LEGACY_DRAWING
                | DRAWING
                | CELL_META
                | PHONETIC_INFO
        )
        || (LIST_PARTS..=LIST_PARTS + 2).contains(&t)
        || (AUTO_FILTER..=FILTERS_LAST).contains(&t)
        || (COND_FORMATS..=CF_LAST).contains(&t)
}

/// Refuses an edit on a sheet with records it cannot move: unknown records, a filter whose
/// columns the edit renumbers, a rule or validation formula that refers to moving cells.
pub(super) fn check_rich(
    recs: &[Rec],
    edit: &Edit,
    scope: &Scope,
    fail: &dyn Fn(String) -> SaveError,
) -> Result<(), SaveError> {
    if let Some(r) = recs
        .iter()
        .find(|r| !records::known(r.rt) && !movable_record(r.rt))
    {
        return Err(fail(blocker(r.rt)));
    }
    if recs
        .iter()
        .any(|r| r.rt == PHONETIC_INFO && r.body.len() != 10)
    {
        return Err(fail("phonetic settings with cell ranges".into()));
    }
    let filtered = recs.iter().any(|r| r.rt == FILTER_COLUMN);
    for r in recs {
        match r.rt {
            AUTO_FILTER if filtered && edit.axis == Axis::Col => {
                if ranges::of(r.rt, &r.body).is_some_and(|v| ranges::cuts(edit, v[0])) {
                    return Err(fail("a filter on the columns".into()));
                }
            }
            ranges::CF_RULE | DVAL => {
                let what = if r.rt == DVAL {
                    "data validation"
                } else {
                    "conditional formats"
                };
                let spans = ranges::formulas(r.rt, &r.body).ok_or_else(|| fail(what.into()))?;
                for (a, z) in spans {
                    if !matches!(shift::shift(&r.body[a..z], scope), Ok(None)) {
                        return Err(fail(format!("{what} with formulas")));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn blocker(t: u16) -> String {
    match t {
        HLINK => "hyperlinks".into(),
        COND_FORMATS => "conditional formats".into(),
        VALIDATIONS => "data validation".into(),
        DRAWING => "pictures or charts".into(),
        LEGACY_DRAWING => "comments".into(),
        AUTO_FILTER => "a filter".into(),
        LIST_PARTS => "a table".into(),
        _ => format!("records (0x{t:04X})"),
    }
}

/// The drawing anchors and tables of sheet `k`, and the chart formulas of the workbook,
/// follow `step` ([`objects_out`]).
pub(super) fn move_objects(wb: &mut Wb, k: usize, step: &RefEdit) -> Result<(), String> {
    let s = &wb.sheets[k];
    let mut changed: Vec<(String, Vec<u8>)> = Vec::new();
    for t in &s.tables {
        if let Some(new) = objects_out::moved_table(&wb.objects[t], step)? {
            changed.push((t.clone(), new));
        }
    }
    if let Some(d) = s.drawing.as_ref().filter(|d| wb.objects.contains_key(*d)) {
        let text = std::str::from_utf8(&wb.objects[d]).map_err(|_| format!("{d}: not UTF-8"))?;
        if let Some(new) = objects_out::moved_anchors(text, step) {
            changed.push((d.clone(), new.into_bytes()));
        }
    }
    for (name, text) in wb.charts.iter_mut().filter(|c| c.0.ends_with(".xml")) {
        if let Some(new) = objects_out::moved_chart(text, step) {
            *text = new.clone();
            changed.push((name.clone(), new.into_bytes()));
        }
    }
    for (name, data) in changed {
        wb.objects.insert(name.clone(), data);
        wb.objects_dirty.insert(name);
    }
    Ok(())
}

/// Moves 3D references to the edited sheet in the formulas of another sheet; `None` when
/// none changed.
/// Rewrites the tokens of every formula of a sheet (cells, shared and array formulas) with
/// `f`; `None` when none changed. A shared formula that would change is refused unless
/// `shared_ok` (its tokens may hold offsets).
pub(super) fn rewrite_formulas(
    recs: &[Rec],
    name: &str,
    f: &Rewrite,
    shared_ok: bool,
) -> Result<Option<Vec<Rec>>, SaveError> {
    let mut out = recs.to_vec();
    let mut changed = false;
    for r in out.iter_mut() {
        let at = match r.rt {
            rt::SHR_FMLA => block_rgce(&r.body, false),
            rt::ARR_FMLA => block_rgce(&r.body, true),
            t => cell_rgce(t, &r.body),
        };
        let Some((a, cce)) = at else {
            continue;
        };
        let moved =
            f(&r.body[a..a + cce]).map_err(|why| err(format!("a formula on `{name}`: {why}")))?;
        if let Some(new) = moved {
            if r.rt == rt::SHR_FMLA && !shared_ok {
                return Err(err(format!(
                    "a shared formula on `{name}` refers to the edited sheet; it cannot move in .xlsb yet"
                )));
            }
            r.body_mut()[a..a + cce].copy_from_slice(&new);
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// A shared or array formula: its range (r1, r2, c1, c2), tokens and extra data.
pub(super) struct Block {
    range: (u32, u32, u32, u32),
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

/// Blocks by their first cell. The first of a cell counts.
type Anchored<'a> = HashMap<(u32, u32), &'a Block>;

fn anchored(blocks: &[Block]) -> Anchored<'_> {
    let mut out = Anchored::new();
    for b in blocks {
        out.entry((b.range.0, b.range.2)).or_insert(b);
    }
    out
}

pub(super) fn rfx(body: &[u8]) -> (u32, u32, u32, u32) {
    (
        u32_at(body, 0),
        u32_at(body, 4),
        u32_at(body, 8),
        u32_at(body, 12),
    )
}

/// The records of the edited sheet after the row/column edit.
pub(super) fn edited_sheet(
    recs: &[Rec],
    edit: &Edit,
    scope: &Scope,
    fail: &dyn Fn(String) -> SaveError,
) -> Result<Vec<Rec>, SaveError> {
    let rows = edit.axis == Axis::Row;
    let blocks = |t: u16| -> Vec<Block> {
        recs.iter()
            .filter(|r| r.rt == t)
            .filter_map(|r| {
                let (a, cce) = block_rgce(&r.body, t == rt::ARR_FMLA)?;
                Some(Block {
                    range: rfx(&r.body),
                    tokens: r.body[a..a + cce].to_vec(),
                    extra: rgcb_of(&r.body, a + cce),
                })
            })
            .collect()
    };
    let (shared, arrays) = (blocks(rt::SHR_FMLA), blocks(rt::ARR_FMLA));
    let mut array_rows: HashMap<u32, &Block> = HashMap::new();
    for b in &arrays {
        array_rows.entry(b.range.0).or_insert(b);
    }
    let (shared, arrays) = (anchored(&shared), anchored(&arrays));
    let mut out: Vec<Rec> = Vec::with_capacity(recs.len());
    let (mut row, mut new_row): (u32, Option<u32>) = (0, Some(0));
    let mut last_col = u32::MAX;
    let mut kept = true;
    let mut in_data = false;
    let mut merges = 0u32;
    let mut cols_open: Option<usize> = None;
    // A BrtACBegin … BrtACEnd block (the row descent) before a row header goes with that row.
    let (mut pending, mut ac_open): (Vec<Rec>, bool) = (Vec::new(), false);
    for r in recs {
        match r.rt {
            rt::BEGIN_SHEET_DATA => in_data = true,
            rt::END_SHEET_DATA => in_data = false,
            _ => {}
        }
        let mut r = r.clone();
        if in_data && (r.rt == AC_BEGIN || ac_open) {
            ac_open = r.rt != AC_END;
            pending.push(r);
            continue;
        }
        if !pending.is_empty() && r.rt != rt::ROW_HDR {
            if new_row.is_some() || !in_data {
                out.append(&mut pending);
            }
            pending.clear();
        }
        if in_data && r.rt == rt::ROW_HDR {
            row = u32_at(&r.body, 0);
            last_col = u32::MAX;
            kept = true;
            new_row = if rows { edit.index(row) } else { Some(row) };
            if let Some(nr) = new_row {
                if nr != row {
                    put_u32(r.body_mut(), 0, nr);
                }
                out.append(&mut pending);
                out.push(r);
            }
            pending.clear();
            continue;
        }
        if in_data && new_row.is_none() {
            // A deleted row: its cells and their attached records go with it.
            if let Some(b) = array_rows.get(&row) {
                if edit.index(b.range.1).is_some() {
                    return Err(fail("an array formula".into()));
                }
            }
            continue;
        }
        if in_data && is_cell(r.rt) {
            let col = if is_short(r.rt) {
                last_col.wrapping_add(1)
            } else {
                u32_at(&r.body, 0)
            };
            last_col = col;
            let new_col = if rows { Some(col) } else { edit.index(col) };
            let Some(nc) = new_col else {
                kept = false;
                if out.last().is_some_and(|m| m.rt == CELL_META) {
                    out.pop();
                }
                if let Some(b) = arrays.get(&(row, col)) {
                    if edit.index(b.range.3).is_some() {
                        return Err(fail("an array formula".into()));
                    }
                }
                continue;
            };
            kept = true;
            if is_short(r.rt) {
                let mut long = nc.to_le_bytes().to_vec();
                long.extend_from_slice(&r.body);
                r = Rec::new(r.rt - 0x0B, long);
            } else if nc != col {
                put_u32(r.body_mut(), 0, nc);
            }
            if let Some((a, cce)) = cell_rgce(r.rt, &r.body) {
                let body = formula_body(
                    &r.body,
                    a,
                    cce,
                    (row, col),
                    edit,
                    scope,
                    &shared,
                    &arrays,
                    fail,
                )?;
                if body != r.body {
                    *r.body_mut() = body;
                }
            }
            out.push(r);
            continue;
        }
        match r.rt {
            rt::SHR_FMLA => continue,
            rt::ARR_FMLA if in_data => {
                if !kept {
                    continue;
                }
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let inside = if edit.insert {
                    edit.at > lo && edit.at <= hi
                } else {
                    edit.at <= hi && edit.at + edit.n > lo
                };
                let (Some(nlo), Some(nhi), false) = (edit.index(lo), edit.index(hi), inside) else {
                    return Err(fail("an array formula".into()));
                };
                let body = r.body_mut();
                put_u32(body, lo_at, nlo);
                put_u32(body, hi_at, nhi);
                if let Some((a, cce)) = block_rgce(body, true) {
                    if let Some(new) = shift::shift(&body[a..a + cce], scope).map_err(fail)? {
                        body[a..a + cce].copy_from_slice(&new);
                    }
                }
            }
            _ if in_data && !kept => continue,
            rt::WS_DIM => {
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let (nlo, nhi) = edit
                    .span(lo, hi)
                    .unwrap_or((lo.min(edit.at), lo.min(edit.at)));
                if (nlo, nhi) != (lo, hi) {
                    let body = r.body_mut();
                    put_u32(body, lo_at, nlo);
                    put_u32(body, hi_at, nhi);
                }
            }
            rt::BEGIN_COL_INFOS => cols_open = Some(out.len()),
            rt::END_COL_INFOS => {
                if cols_open.take() == Some(out.len()) {
                    // Every column record went: the block goes too.
                    out.pop();
                    continue;
                }
            }
            rt::COL_INFO if !rows => {
                let (a, z) = (u32_at(&r.body, 0), u32_at(&r.body, 4).min(16_383));
                let Some((na, nz)) = edit.span(a, z) else {
                    continue;
                };
                if (na, nz) != (a, u32_at(&r.body, 4)) {
                    let body = r.body_mut();
                    put_u32(body, 0, na);
                    put_u32(body, 4, nz);
                }
            }
            t if ranges::is_ranged(t) && !in_data => {
                let Some(old) = ranges::of(t, &r.body) else {
                    return Err(fail(blocker(t)));
                };
                let new = ranges::moved(&old, edit);
                if new.is_empty() {
                    if t == HLINK {
                        // Every linked cell is deleted: the link goes with them.
                        continue;
                    }
                    return Err(fail(format!("{} on deleted cells only", blocker(t))));
                }
                if new != old {
                    let body = ranges::with_ranges(t, &r.body, &new);
                    *r.body_mut() = body;
                }
            }
            rt::BEGIN_MERGE_CELLS => merges = 0,
            rt::MERGE_CELL => {
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let Some((nlo, nhi)) = edit.span(lo, hi) else {
                    continue;
                };
                let one = if rows {
                    nlo == nhi && c1 == c2
                } else {
                    nlo == nhi && r1 == r2
                };
                if one {
                    continue;
                }
                if (nlo, nhi) != (lo, hi) {
                    let body = r.body_mut();
                    put_u32(body, lo_at, nlo);
                    put_u32(body, hi_at, nhi);
                }
                merges += 1;
            }
            rt::END_MERGE_CELLS => {
                let begin = out
                    .iter()
                    .rposition(|x| x.rt == rt::BEGIN_MERGE_CELLS)
                    .unwrap_or(0);
                if merges == 0 {
                    out.truncate(begin);
                    continue;
                }
                if u32_at(&out[begin].body, 0) != merges {
                    let b = out[begin].body_mut();
                    if b.len() >= 4 {
                        put_u32(b, 0, merges);
                    }
                }
            }
            _ => {}
        }
        out.push(r);
    }
    if !rows {
        respan(&mut out);
    }
    Ok(out)
}

/// Fresh column spans on every row header, after cells moved between columns.
pub(super) fn respan(recs: &mut [Rec]) {
    let mut hdr: Option<usize> = None;
    let mut cols: Vec<u32> = Vec::new();
    let fix = |recs: &mut [Rec], hdr: Option<usize>, cols: &mut Vec<u32>| {
        if let Some(h) = hdr {
            let body = super::super::sheet_out::with_spans(&recs[h].body, cols);
            if body != recs[h].body {
                *recs[h].body_mut() = body;
            }
        }
        cols.clear();
    };
    for i in 0..recs.len() {
        match recs[i].rt {
            rt::ROW_HDR => {
                fix(recs, hdr, &mut cols);
                hdr = Some(i);
            }
            rt::END_SHEET_DATA => {
                fix(recs, hdr, &mut cols);
                hdr = None;
            }
            t if is_cell(t) && hdr.is_some() => cols.push(u32_at(&recs[i].body, 0)),
            _ => {}
        }
    }
}

/// A formula cell body after the edit: a shared formula is unshared into the cell (from its
/// old position `base`), an array member's anchor moves, and references move.
#[allow(clippy::too_many_arguments)]
pub(super) fn formula_body(
    body: &[u8],
    a: usize,
    cce: usize,
    base: (u32, u32),
    edit: &Edit,
    scope: &Scope,
    shared: &Anchored<'_>,
    arrays: &Anchored<'_>,
    fail: &dyn Fn(String) -> SaveError,
) -> Result<Vec<u8>, SaveError> {
    let rgce = &body[a..a + cce];
    let mut extra = rgcb_of(body, a + cce);
    let rgcb = extra.get(4..).unwrap_or_default().to_vec();
    let tokens = match super::super::ptg12::exp_target(rgce, &rgcb) {
        Some((ar, ac)) => {
            if let Some(s) = shared.get(&(ar, ac)) {
                extra = s.extra.clone();
                let col = u16::try_from(base.1).map_err(|_| fail("a shared formula".into()))?;
                let abs = shift::unshare(&s.tokens, (base.0, col), Biff::V12).map_err(fail)?;
                shift::shift(&abs, scope).map_err(fail)?.unwrap_or(abs)
            } else if arrays.contains_key(&(ar, ac)) {
                let (mut r, mut c) = (ar, ac);
                let moved = if edit.axis == Axis::Row {
                    edit.index(r).map(|v| r = v)
                } else {
                    edit.index(c).map(|v| c = v)
                };
                moved.ok_or_else(|| fail("an array formula".into()))?;
                let mut t = rgce.to_vec();
                put_u32(&mut t, 1, r);
                if extra.len() >= 8 {
                    put_u32(&mut extra, 4, c);
                }
                t
            } else {
                rgce.to_vec()
            }
        }
        None => shift::shift(rgce, scope)
            .map_err(fail)?
            .unwrap_or_else(|| rgce.to_vec()),
    };
    let mut out = body[..a - 4].to_vec();
    out.extend((tokens.len() as u32).to_le_bytes());
    out.extend(tokens);
    out.extend(extra);
    Ok(out)
}
