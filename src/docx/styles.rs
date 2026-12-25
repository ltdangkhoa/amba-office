//! Style and numbering lookup: style ids, names, types, `basedOn` chains, the numbering a
//! paragraph style carries, outline levels, and the list definitions of `numbering.xml`.
//! The engine only references existing definitions; it never adds or edits styles.

use std::collections::BTreeMap;

use crate::verifier::xml::El;

use super::{attr, child_val};
use crate::opc::{EResult, Parts};

#[derive(Clone, Debug)]
pub struct StyleInfo {
    pub id: String,
    pub name: String,
    /// `paragraph`, `character`, `table`, `numbering`.
    pub kind: String,
    pub based_on: Option<String>,
    /// `w:numPr` of the style: (numId, ilvl).
    pub num: Option<(String, u32)>,
    pub outline: Option<u32>,
    /// `w:ind` of the style.
    pub ind: Option<El>,
    pub default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Styles {
    pub list: Vec<StyleInfo>,
    /// numId → abstractNumId.
    pub nums: BTreeMap<String, String>,
    /// abstractNumId → level formats (`bullet`, `decimal`, …) by ilvl.
    pub abstracts: BTreeMap<String, BTreeMap<u32, String>>,
}

fn num_pr(ppr: Option<&El>) -> Option<(String, u32)> {
    let np = ppr?.child("numPr")?;
    let id = child_val(np, "numId")?;
    let lvl = child_val(np, "ilvl")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    Some((id, lvl))
}

fn key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

impl Styles {
    pub fn load(parts: &mut Parts, main: &str) -> EResult<Self> {
        let mut s = Styles::default();
        let rels = parts.rels_of(main)?;
        let target = |kind: &str| {
            rels.iter()
                .find(|r| r.kind == kind && !r.external)
                .map(|r| r.target.clone())
        };
        if let Some(sp) = target("styles").filter(|p| parts.has_part(p)) {
            for e in parts.doc(&sp)?.root.els().filter(|e| e.local() == "style") {
                let ppr = e.child("pPr");
                s.list.push(StyleInfo {
                    id: attr(e, "styleId").unwrap_or("").to_string(),
                    name: child_val(e, "name").unwrap_or_default(),
                    kind: attr(e, "type").unwrap_or("paragraph").to_string(),
                    based_on: child_val(e, "basedOn"),
                    num: num_pr(ppr),
                    outline: ppr
                        .and_then(|p| child_val(p, "outlineLvl"))
                        .and_then(|v| v.parse().ok()),
                    ind: ppr.and_then(|p| p.child("ind")).cloned(),
                    default: attr(e, "default").is_some_and(|v| matches!(v, "1" | "true" | "on")),
                });
            }
        }
        if let Some(np) = target("numbering").filter(|p| parts.has_part(p)) {
            let root = &parts.doc(&np)?.root;
            for a in root.els().filter(|e| e.local() == "abstractNum") {
                let id = attr(a, "abstractNumId").unwrap_or("").to_string();
                let lv = a
                    .els()
                    .filter(|l| l.local() == "lvl")
                    .filter_map(|l| {
                        Some((
                            attr(l, "ilvl")?.parse().ok()?,
                            child_val(l, "numFmt").unwrap_or_else(|| "decimal".into()),
                        ))
                    })
                    .collect();
                s.abstracts.insert(id, lv);
            }
            for n in root.els().filter(|e| e.local() == "num") {
                if let (Some(id), Some(a)) = (attr(n, "numId"), child_val(n, "abstractNumId")) {
                    s.nums.insert(id.to_string(), a);
                }
            }
        }
        Ok(s)
    }

    pub fn get(&self, id: &str) -> Option<&StyleInfo> {
        self.list.iter().find(|s| s.id == id)
    }

    pub fn default_of(&self, kind: &str) -> Option<&StyleInfo> {
        self.list.iter().find(|s| s.kind == kind && s.default)
    }

    /// Resolves a style id or name ("Heading 1", "heading1", "List Bullet") of `kind`;
    /// unknown styles are refused with the available ones listed.
    pub fn resolve(&self, want: &str, kind: &str) -> EResult<String> {
        let pool: Vec<&StyleInfo> = self.list.iter().filter(|s| s.kind == kind).collect();
        let hit = pool
            .iter()
            .find(|s| s.id == want)
            .or_else(|| pool.iter().find(|s| s.name == want))
            .or_else(|| {
                pool.iter()
                    .find(|s| key(&s.id) == key(want) || key(&s.name) == key(want))
            });
        if let Some(s) = hit {
            return Ok(s.id.clone());
        }
        if kind == "paragraph" && key(want) == "normal" {
            if let Some(d) = self.default_of("paragraph") {
                return Ok(d.id.clone());
            }
        }
        let names: Vec<String> = pool
            .iter()
            .take(60)
            .map(|s| {
                if s.name.is_empty() || s.name == s.id {
                    s.id.clone()
                } else {
                    format!("{} ('{}')", s.id, s.name)
                }
            })
            .collect();
        Err(format!(
            "no {kind} style '{want}' in this document (available: {}{})",
            names.join(", "),
            if pool.len() > 60 { ", …" } else { "" }
        ))
    }

    /// Walks the `basedOn` chain (the style first).
    fn chain(&self, id: &str) -> Vec<&StyleInfo> {
        let mut out = vec![];
        let mut cur = Some(id.to_string());
        while let Some(c) = cur {
            let Some(s) = self.get(&c) else { break };
            if out.len() > 16 || out.iter().any(|x: &&StyleInfo| x.id == s.id) {
                break;
            }
            out.push(s);
            cur = s.based_on.clone();
        }
        out
    }

    /// Numbering a paragraph style applies (own or inherited).
    pub fn style_num(&self, id: &str) -> Option<(String, u32)> {
        self.chain(id).into_iter().find_map(|s| s.num.clone())
    }

    /// The indents a list style sets itself (own or inherited down to the style with the
    /// numbering): they win over those of the list level only while the numbering is the style's.
    pub fn list_ind(&self, id: &str) -> Option<El> {
        let chain = self.chain(id);
        let with_num = chain.iter().position(|s| s.num.is_some())?;
        let mut out: Option<El> = None;
        for ind in chain[..=with_num].iter().filter_map(|s| s.ind.as_ref()) {
            match &mut out {
                None => out = Some(ind.clone()),
                Some(o) => {
                    for (k, v) in &ind.attrs {
                        if o.get(k).is_none() {
                            o.set(k, v);
                        }
                    }
                }
            }
        }
        out
    }

    pub fn outline_level(&self, id: &str) -> Option<u32> {
        self.chain(id).into_iter().find_map(|s| s.outline)
    }

    /// Heading level of a paragraph style (outline level + 1, or "Heading N" by id/name).
    pub fn heading_level(&self, id: &str) -> Option<u32> {
        if let Some(l) = self.outline_level(id).filter(|l| *l < 9) {
            return Some(l + 1);
        }
        let s = self.get(id)?;
        for n in [&s.id, &s.name] {
            let k = key(n);
            if let Some(d) = k
                .strip_prefix("heading")
                .and_then(|d| d.parse::<u32>().ok())
            {
                return Some(d);
            }
            if k == "title" {
                return Some(0);
            }
        }
        None
    }

    /// Level format of a numbering definition (`bullet`, `decimal`, `lowerLetter`, …).
    pub fn num_format(&self, num_id: &str, ilvl: u32) -> Option<String> {
        self.abstracts
            .get(self.nums.get(num_id)?)?
            .get(&ilvl)
            .cloned()
    }

    pub fn is_bullet(&self, num_id: &str, ilvl: u32) -> bool {
        self.num_format(num_id, ilvl).as_deref() == Some("bullet")
    }
}
