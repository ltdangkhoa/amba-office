//! Sheet steps of a structural `.xlsb` edit ([`super::apply`]): add, rename, delete and
//! reorder sheets.

use super::*;

pub(super) fn check_name(wb: &Wb, name: &str) -> Result<(), SaveError> {
    let bad = name.is_empty()
        || name.encode_utf16().count() > MAX_SHEET_NAME
        || name.contains(['[', ']', ':', '*', '?', '/', '\\']);
    if bad {
        return Err(err(format!("`{name}` is not a valid sheet name")));
    }
    if wb
        .names()
        .iter()
        .any(|n| n.to_lowercase() == name.to_lowercase())
    {
        return Err(err(format!("a sheet `{name}` already exists")));
    }
    Ok(())
}

pub(super) fn rename(wb: &mut Wb, from: &str, to: &str) -> Result<(), SaveError> {
    let i = wb.index_of(from)?;
    check_name(wb, to)?;
    if wb.sheet_mentioned_by_chart(from) {
        return Err(err(format!(
            "a chart uses `{from}`; renaming it is not saved to .xlsb yet"
        )));
    }
    wb.pivots.rename(from, to).map_err(err)?;
    let at = wb.bundle_indexes()[i];
    let (head, rel, _) = bundle_fields(&wb.book[at].body);
    *wb.book[at].body_mut() = bundle_body(head, rel.as_deref(), to);
    wb.sheets[i].name = to.to_string();
    Ok(())
}

pub(super) fn delete_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    let k = wb.index_of(name)?;
    if wb.sheets.len() < 2 {
        return Err(err("a workbook keeps at least one sheet"));
    }
    let Some(part) = wb.sheets[k].part.clone() else {
        return Err(err(format!(
            "`{name}` is a chart or macro sheet; deleting it is not saved to .xlsb yet"
        )));
    };
    if wb.sheets[k].threaded {
        return Err(err(format!(
            "`{name}` has threaded comments; deleting it is not saved to .xlsb yet"
        )));
    }
    if wb.sheets[k].linked {
        return Err(err(format!(
            "`{name}` has comments, pictures, tables or links; deleting it is not saved to .xlsb yet"
        )));
    }
    if wb.sheet_mentioned_by_chart(name) {
        return Err(err(format!(
            "a chart uses `{name}`; deleting it is not saved to .xlsb yet"
        )));
    }
    wb.pivots.check_delete(name).map_err(err)?;
    // References to the sheet become `#REF!`, as Excel writes them.
    let (xti, books) = wb.book_refs();
    let gone: Vec<u16> = (0..xti.len() as u16)
        .filter(|&i| {
            let (book, first, last) = xti[i as usize];
            matches!(books.get(book as usize), Some(SupBook::Own))
                && first == last
                && usize::try_from(first).ok() == Some(k)
        })
        .collect();
    if !gone.is_empty() {
        let drop = |t: &[u8]| shift::drop_sheet(t, &gone, Biff::V12);
        for r in wb.book.iter_mut().filter(|r| r.rt == rt::NAME) {
            let Some((a, cce)) = name_rgce(&r.body) else {
                continue;
            };
            if let Some(new) =
                drop(&r.body[a..a + cce]).map_err(|why| err(format!("a defined name: {why}")))?
            {
                r.body_mut()[a..a + cce].copy_from_slice(&new);
            }
        }
        for s in wb.sheets.iter_mut() {
            let Some(data) = &s.data else {
                continue;
            };
            if let Some(new) = rewrite_formulas(&parse(data)?, &s.name, &drop, true)? {
                s.data = Some(serialize(&new));
                s.dirty = true;
            }
        }
    }
    let at = wb.bundle_indexes()[k];
    wb.book.remove(at);
    wb.sheets.remove(k);
    if wb.added.remove(&part).is_none() {
        wb.remove_part(&part);
    } else {
        drop_element(
            &mut wb.types,
            "Override",
            &format!("PartName=\"/{}\"", xml_attr(&part)),
        );
        let target = part.trim_start_matches("xl/");
        drop_element(
            &mut wb.rels,
            "Relationship",
            &format!("Target=\"{}\"", xml_attr(target)),
        );
    }
    wb.remap_sheets(&|i| match i.cmp(&k) {
        std::cmp::Ordering::Less => Some(i),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(i - 1),
    })
}

/// A worksheet part with no cells.
pub(super) fn empty_sheet() -> Vec<u8> {
    let mut out = Vec::new();
    put_record(&mut out, rt::BEGIN_SHEET, &[]);
    put_record(&mut out, rt::WS_DIM, &[0; 16]);
    put_record(&mut out, rt::BEGIN_SHEET_DATA, &[]);
    put_record(&mut out, rt::END_SHEET_DATA, &[]);
    put_record(&mut out, rt::END_SHEET, &[]);
    out
}

pub(super) fn add_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    check_name(wb, name)?;
    let taken = |p: &str| {
        wb.entries.iter().any(|e| e == p) && !wb.removed.contains(p) || wb.added.contains_key(p)
    };
    let n = (1..)
        .find(|n| !taken(&format!("xl/worksheets/sheet{n}.bin")))
        .unwrap_or(1);
    let part = format!("xl/worksheets/sheet{n}.bin");
    let rid = (1..)
        .map(|k| format!("rId{k}"))
        .find(|id| !wb.rels.contains(&format!("Id=\"{id}\"")))
        .unwrap_or_default();
    let tab = wb
        .bundle_indexes()
        .iter()
        .map(|&i| u32_at(&wb.book[i].body, 4))
        .max()
        .unwrap_or(0)
        + 1;
    let mut head = [0u8; 8];
    head[4..].copy_from_slice(&tab.to_le_bytes());
    let end = wb
        .book
        .iter()
        .position(|r| r.rt == rt::END_BUNDLE_SHS)
        .ok_or_else(|| err("the workbook has no sheet list"))?;
    wb.book.insert(
        end,
        Rec::new(rt::BUNDLE_SH, bundle_body(head, Some(&rid), name)),
    );
    insert_before(
        &mut wb.rels,
        "</Relationships>",
        &format!(
            r#"<Relationship Id="{rid}" Type="{REL_WORKSHEET}" Target="worksheets/sheet{n}.bin"/>"#
        ),
    )?;
    insert_before(
        &mut wb.types,
        "</Types>",
        &format!(r#"<Override PartName="/{part}" ContentType="{WORKSHEET_TYPE}"/>"#),
    )?;
    let data = empty_sheet();
    wb.added.insert(part.clone(), data.clone());
    wb.sheets.push(Sheet {
        name: name.to_string(),
        part: Some(part),
        data: Some(data),
        dirty: true,
        linked: false,
        blocked: None,
        threaded: false,
        notes: (None, None),
        rels: None,
        index: None,
        drawing: None,
        tables: Vec::new(),
    });
    Ok(())
}

pub(super) fn reorder(wb: &mut Wb, final_names: &[String]) -> Result<(), SaveError> {
    let names = wb.names();
    if final_names.len() != names.len() {
        return Err(err("the sheets of the edit do not match the .xlsb"));
    }
    // perm[new] = old
    let perm: Vec<usize> = final_names
        .iter()
        .map(|n| wb.index_of(n))
        .collect::<Result<_, _>>()?;
    let at = wb.bundle_indexes();
    let bundles: Vec<Rec> = at.iter().map(|&i| wb.book[i].clone()).collect();
    for (new, &old) in perm.iter().enumerate() {
        wb.book[at[new]] = bundles[old].clone();
    }
    let mut sheets: Vec<Option<Sheet>> = std::mem::take(&mut wb.sheets)
        .into_iter()
        .map(Some)
        .collect();
    wb.sheets = perm.iter().filter_map(|&old| sheets[old].take()).collect();
    let inverse: BTreeMap<usize, usize> = perm.iter().enumerate().map(|(n, &o)| (o, n)).collect();
    wb.remap_sheets(&|i| inverse.get(&i).copied())
}
