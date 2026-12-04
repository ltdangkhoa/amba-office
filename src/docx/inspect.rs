//! `document_inspect`: a bounded structural summary of a document — body blocks with their
//! numbers (paragraph style, list level, text, fields, bookmarks, content controls; tables
//! with their cells), sections with headers/footers, the styles and list definitions the
//! document has — everything `document_edit` ops address.

use serde_json::{json, Value};

use super::select::{self, heading_level};
use super::text::para_text;
use super::{attr, child_val, hf, p_style, table, Document};
use crate::opc::EResult;

const MAX_TEXT: usize = 300;
const MAX_ROWS: usize = 40;
const MAX_STYLES: usize = 120;

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn fields(e: &crate::verifier::xml::El) -> Vec<String> {
    let mut out = vec![];
    let mut cur: Option<String> = None;
    e.walk(&mut |x| match x.local() {
        "fldSimple" => out.push(attr(x, "instr").unwrap_or("").trim().to_string()),
        "fldChar" if attr(x, "fldCharType") == Some("begin") => cur = Some(String::new()),
        "instrText" => {
            if let Some(c) = cur.as_mut() {
                c.push_str(&x.text());
            }
        }
        "fldChar"
            if attr(x, "fldCharType") == Some("separate")
                || attr(x, "fldCharType") == Some("end") =>
        {
            if let Some(c) = cur.take() {
                out.push(c.trim().to_string());
            }
        }
        _ => {}
    });
    out.into_iter()
        .filter(|f| !f.is_empty())
        .map(|f| clip(&f, 80))
        .collect()
}

impl Document {
    pub fn inspect(&mut self, from: usize, limit: usize) -> EResult<Value> {
        let styles = self.styles()?.clone();
        let template = {
            let main = self.main.clone();
            self.content_type_of(&main)?.as_deref() == Some(super::CT_TEMPLATE_MAIN)
        };
        let body = self.body()?.clone();
        let tables = table::tables(&body);
        let content: Vec<&crate::verifier::xml::El> =
            body.els().filter(|e| e.local() != "sectPr").collect();
        let mut blocks = vec![];
        let mut paragraphs = 0;
        for (i, b) in content.iter().enumerate() {
            if b.local() == "p" {
                paragraphs += 1;
            }
            if i + 1 < from || blocks.len() >= limit {
                continue;
            }
            let mut v = json!({ "block": i + 1 });
            match b.local() {
                "p" => {
                    let style = p_style(b).unwrap_or_else(|| {
                        styles
                            .default_of("paragraph")
                            .map(|s| s.id.clone())
                            .unwrap_or_else(|| "Normal".into())
                    });
                    v["kind"] = json!("paragraph");
                    v["style"] = json!(style);
                    if let Some(l) = heading_level(b, &styles) {
                        v["heading_level"] = json!(l);
                    }
                    let np = b.child("pPr").and_then(|p| p.child("numPr"));
                    let num = np
                        .and_then(|n| child_val(n, "numId"))
                        .or_else(|| styles.style_num(&style).map(|x| x.0));
                    if let Some(id) = num.filter(|id| id != "0") {
                        let lvl = np
                            .and_then(|n| child_val(n, "ilvl"))
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        v["list"] = json!({ "num_id": id, "level": lvl, "format": styles.num_format(&id, lvl) });
                    }
                    let t = para_text(b);
                    if !t.is_empty() {
                        v["text"] = json!(clip(&t, MAX_TEXT));
                    }
                    if b.child("pPr").and_then(|p| p.child("sectPr")).is_some() {
                        v["section_break"] = json!(true);
                    }
                }
                "tbl" => {
                    let n = tables
                        .iter()
                        .position(|l| l.block == i && l.path.is_empty())
                        .map(|k| k + 1);
                    let cells = table::texts(b);
                    v["kind"] = json!("table");
                    v["table"] = json!(n);
                    v["style"] = json!(b.child("tblPr").and_then(|p| child_val(p, "tblStyle")));
                    v["rows"] = json!(cells.len());
                    v["cols"] = json!(cells.iter().map(|r| r.len()).max().unwrap_or(0));
                    v["cells"] = json!(cells
                        .iter()
                        .take(MAX_ROWS)
                        .map(|r| r.iter().map(|c| clip(c, 120)).collect::<Vec<_>>())
                        .collect::<Vec<_>>());
                    if cells.len() > MAX_ROWS {
                        v["rows_truncated"] = json!(true);
                    }
                }
                "sdt" => {
                    v["kind"] = json!("content_control");
                    let pr = b.child("sdtPr");
                    v["tag"] = json!(pr.and_then(|p| child_val(p, "tag")));
                    v["title"] = json!(pr.and_then(|p| child_val(p, "alias")));
                    let t: Vec<String> = select::paragraphs(b)
                        .iter()
                        .map(|(_, p)| para_text(p))
                        .filter(|t| !t.is_empty())
                        .take(20)
                        .map(|t| clip(&t, 160))
                        .collect();
                    v["text"] = json!(t);
                    let inner: Vec<usize> = tables
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| l.block == i)
                        .map(|(k, _)| k + 1)
                        .collect();
                    if !inner.is_empty() {
                        v["tables"] = json!(inner);
                    }
                }
                other => v["kind"] = json!(other),
            }
            let f = fields(b);
            if !f.is_empty() {
                v["fields"] = json!(f);
            }
            let marks: Vec<String> = b
                .find_all("bookmarkStart")
                .iter()
                .filter_map(|s| attr(s, "name"))
                .filter(|n| !n.starts_with('_'))
                .map(String::from)
                .collect();
            if !marks.is_empty() {
                v["bookmarks"] = json!(marks);
            }
            let inline: Vec<Value> = b
                .find_all("sdt")
                .iter()
                .map(|s| {
                    let pr = s.child("sdtPr");
                    json!({ "tag": pr.and_then(|p| child_val(p, "tag")), "title": pr.and_then(|p| child_val(p, "alias")) })
                })
                .collect();
            if b.local() == "p" && !inline.is_empty() {
                v["content_controls"] = json!(inline);
            }
            blocks.push(v);
        }
        let mut secs = vec![];
        for s in hf::sections(self)? {
            let mut list = vec![];
            for r in &s.refs {
                let text = if self.has_part(&r.part) {
                    select::paragraphs(&self.doc(&r.part)?.root)
                        .iter()
                        .map(|(_, p)| para_text(p))
                        .filter(|t| !t.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    String::new()
                };
                let f = if self.has_part(&r.part) {
                    fields(&self.doc(&r.part)?.root)
                } else {
                    vec![]
                };
                list.push(json!({ "kind": r.kind, "type": r.ty, "part": r.part, "text": clip(&text, MAX_TEXT), "fields": f }));
            }
            secs.push(json!({ "section": s.number, "block": s.block + 1, "headers_footers": list, "first_page_different": s.title_page }));
        }
        let by_kind = |k: &str| -> Vec<Value> {
            styles
                .list
                .iter()
                .filter(|s| s.kind == k)
                .take(MAX_STYLES)
                .map(|s| {
                    let mut v = json!({ "id": s.id, "name": s.name });
                    if s.default {
                        v["default"] = json!(true);
                    }
                    if let Some(n) = &s.num {
                        v["list"] = json!(styles.num_format(&n.0, n.1));
                    }
                    v
                })
                .collect()
        };
        let lists: Vec<Value> = styles
            .nums
            .keys()
            .take(60)
            .map(|id| json!({ "num_id": id, "format": styles.num_format(id, 0) }))
            .collect();
        let mut revisions = 0;
        let mut comments = 0;
        body.walk(&mut |e| {
            if super::revise::is_revision(e) {
                revisions += 1;
            }
            if e.local() == "commentRangeStart" {
                comments += 1;
            }
        });
        let ccs: Vec<Value> = select::controls(&body)
            .into_iter()
            .map(|(l, tag, alias, block_level)| json!({ "block": l.block + 1, "tag": tag, "title": alias, "block_level": block_level }))
            .collect();
        Ok(json!({
            "format": "docx",
            "template": template,
            "blocks_total": content.len(),
            "paragraphs": paragraphs,
            "tables": tables.len(),
            "from": from,
            "blocks": blocks,
            "truncated": content.len() > from.saturating_sub(1) + limit,
            "sections": secs,
            "content_controls": ccs,
            "styles": { "paragraph": by_kind("paragraph"), "character": by_kind("character"), "table": by_kind("table") },
            "lists": lists,
            "tracked_changes": revisions,
            "comments_anchored": comments,
        }))
    }
}
