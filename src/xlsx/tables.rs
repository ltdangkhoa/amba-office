//! New Excel tables (ListObjects) over an existing block of cells (the `workbook`
//! tool's `add_table`). The header row must already hold distinct, non-empty texts: Excel
//! repairs a table whose column names differ from its header cells.

use crate::verifier::xml::{El, Node};

use super::{cells::find_cell, insert_ordered, parse_range, EResult, Workbook};

const CT_TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const DEFAULT_STYLE: &str = "TableStyleMedium2";

fn esc(s: &str) -> String {
    crate::xml_chars::clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl Workbook {
    pub(super) fn shared_texts(&mut self) -> EResult<Vec<String>> {
        if !self.has_part("xl/sharedStrings.xml") {
            return Ok(vec![]);
        }
        Ok(self
            .doc("xl/sharedStrings.xml")?
            .root
            .els()
            .map(|si| si.find_all("t").iter().map(|t| t.text()).collect())
            .collect())
    }

    /// Every table on any sheet: (display name, table id, sheet part, ref).
    pub(super) fn all_tables(&mut self) -> EResult<Vec<(String, u32, String, String)>> {
        let mut out = vec![];
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "table")
            {
                let d = self.doc(&rel.target)?;
                let name = d
                    .root
                    .get("displayName")
                    .or(d.root.get("name"))
                    .unwrap_or("")
                    .to_string();
                let id = d.root.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
                let r = d.root.get("ref").unwrap_or("").to_string();
                out.push((name, id, s.part.clone(), r));
            }
        }
        Ok(out)
    }

    /// Why rows `r0..=r1`, columns `c0..=c1` of the sheet `part` cannot hold a new table
    /// because another table is there.
    pub(super) fn table_overlap(
        &mut self,
        part: &str,
        (r0, c0, r1, c1): (u32, u32, u32, u32),
    ) -> EResult<Option<String>> {
        for (n, _, p, r) in self.all_tables()? {
            if p == part {
                if let Ok((x, y)) = parse_range(&r) {
                    if x.row <= r1 && r0 <= y.row && x.col <= c1 && c0 <= y.col {
                        return Ok(Some(format!("overlaps table '{n}' ({r})")));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Adds a table over `range` (header row first) on the sheet `part`. Returns its name.
    pub fn add_table(
        &mut self,
        part: &str,
        range: &str,
        name: Option<&str>,
        style: Option<&str>,
    ) -> EResult<String> {
        let (a, b) = parse_range(&range.to_ascii_uppercase())?;
        if b.row <= a.row {
            return Err(format!(
                "table range '{range}' needs a header row and at least one data row"
            ));
        }
        let existing = self.all_tables()?;
        let name = match name {
            Some(n) => {
                super::objects::validate_name(n).map_err(|_| {
                    format!("'{n}' is not a valid table name (letters, digits, _ ; no spaces)")
                })?;
                if existing.iter().any(|t| t.0.eq_ignore_ascii_case(n)) {
                    return Err(format!("a table named '{n}' already exists"));
                }
                n.to_string()
            }
            None => (1..)
                .map(|i| format!("Table{i}"))
                .find(|n| !existing.iter().any(|t| t.0.eq_ignore_ascii_case(n)))
                .unwrap_or_default(),
        };
        let area = (a.row, a.col, b.row, b.col);
        if let Some(why) = self.table_overlap(part, area)? {
            return Err(format!("range '{range}' {why}"));
        }
        if let Some(why) = self.table_area_refusal(part, area)? {
            return Err(format!("range '{range}': {why}"));
        }
        let sst = self.shared_texts()?;
        let mut headers: Vec<String> = vec![];
        {
            let d = self.doc(part)?;
            for col in a.col..=b.col {
                let cell = super::cell_name(a.row, col);
                let text = find_cell(&d.root, a.row, col)
                    .map(|c| super::inspect::cell_value(c, &sst))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Null => String::new(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let text = text.trim().to_string();
                if text.is_empty() {
                    return Err(format!(
                        "header cell {cell} is empty; write the header row before add_table"
                    ));
                }
                if headers.iter().any(|h| h.eq_ignore_ascii_case(&text)) {
                    return Err(format!("header '{text}' appears twice in the header row; table columns need distinct names"));
                }
                headers.push(text);
            }
        }
        let id = existing.iter().map(|t| t.1).max().unwrap_or(0) + 1;
        let r = format!(
            "{}:{}",
            super::cell_name(a.row, a.col),
            super::cell_name(b.row, b.col)
        );
        let cols: String = headers
            .iter()
            .enumerate()
            .map(|(i, h)| format!(r#"<tableColumn id="{}" name="{}"/>"#, i + 1, esc(h)))
            .collect();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<table xmlns="{ns}" id="{id}" name="{name}" displayName="{name}" ref="{r}" totalsRowShown="0"><autoFilter ref="{r}"/><tableColumns count="{n}">{cols}</tableColumns><tableStyleInfo name="{style}" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>"#,
            ns = super::NS_MAIN,
            n = headers.len(),
            style = esc(style.unwrap_or(DEFAULT_STYLE)),
        );
        let (ti, tpart) = self.next_part("xl/tables/table", ".xml");
        self.put_new(&tpart, crate::verifier::xml::parse(xml.as_bytes())?.root);
        self.add_content_type(&tpart, CT_TABLE)?;
        let rid = self.add_rel(part, "table", &format!("../tables/table{ti}.xml"))?;
        let rp = self.r_prefix(part)?;
        let d = self.doc(part)?;
        let tp = El::new("tablePart").with_attr(&format!("{rp}:id"), &rid);
        match d.root.child_mut("tableParts") {
            Some(parts) => {
                parts.children.push(Node::El(tp));
                let n = parts.els().count();
                parts.set("count", &n.to_string());
            }
            None => insert_ordered(
                &mut d.root,
                El::new("tableParts").with_attr("count", "1").with_child(tp),
                &["extLst"],
            ),
        }
        self.touch(part);
        Ok(name)
    }
}
