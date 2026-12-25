//! DrawingML text bodies (`p:txBody` / `a:txBody`): read paragraphs, replace paragraphs
//! keeping the paragraph (`a:pPr`) and run (`a:rPr`) properties of the text they replace,
//! and find/replace across runs (text split over several runs keeps the first run's
//! formatting).

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

/// A run given by the caller: plain text keeps the formatting of the run it replaces;
/// the optional fields override it.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RunSpec {
    /// Plain text, formatted like the run it replaces.
    Text(String),
    /// Text with formatting overrides; `None` fields keep the replaced run's value.
    Styled {
        /// The run text; `\n` becomes a line break (`a:br`).
        text: String,
        /// Bold on or off.
        #[serde(default)]
        bold: Option<bool>,
        /// Italic on or off.
        #[serde(default)]
        italic: Option<bool>,
        /// Single underline on or off.
        #[serde(default)]
        underline: Option<bool>,
        /// Points, e.g. 18.
        #[serde(default)]
        size: Option<f64>,
        /// RRGGBB.
        #[serde(default)]
        color: Option<String>,
        /// Typeface for Latin and East Asian text, e.g. a monospace font for code.
        #[serde(default)]
        font: Option<String>,
    },
}

impl RunSpec {
    /// The run's text.
    pub fn text(&self) -> &str {
        match self {
            RunSpec::Text(t) => t,
            RunSpec::Styled { text, .. } => text,
        }
    }
}

/// A paragraph given by the caller: a plain string, or an object with text or runs, outline
/// level and bullet. Paragraph properties are kept from the paragraph it replaces.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ParaSpec {
    /// Plain text in one run (`\n` becomes a line break).
    Text(String),
    /// A paragraph with options.
    Full {
        /// Paragraph text in one run; ignored when `runs` is given.
        #[serde(default)]
        text: Option<String>,
        /// Runs, each formatted like the replaced paragraph's run at the same position (or its last run).
        #[serde(default)]
        runs: Option<Vec<RunSpec>>,
        /// Outline level 0–8 (bullet indent).
        #[serde(default)]
        level: Option<u8>,
        /// `false`: no bullet character (plain paragraph inside a bulleted body).
        #[serde(default)]
        bullet: Option<bool>,
    },
}

impl ParaSpec {
    fn level(&self) -> Option<u8> {
        match self {
            ParaSpec::Full { level, .. } => *level,
            _ => None,
        }
    }

    fn bullet(&self) -> Option<bool> {
        match self {
            ParaSpec::Full { bullet, .. } => *bullet,
            _ => None,
        }
    }

    /// The paragraph's text without formatting (runs concatenated).
    pub fn plain(&self) -> String {
        match self {
            ParaSpec::Text(t) => t.clone(),
            ParaSpec::Full { text, runs, .. } => match runs {
                Some(r) => r.iter().map(|x| x.text()).collect(),
                None => text.clone().unwrap_or_default(),
            },
        }
    }
}

/// Text of one paragraph (`a:br` → `\n`).
pub fn para_text(p: &El) -> String {
    let mut s = String::new();
    for c in p.els() {
        match c.local() {
            "r" | "fld" => s.push_str(&c.child("t").map(|t| t.text()).unwrap_or_default()),
            "br" => s.push('\n'),
            _ => {}
        }
    }
    s
}

/// Text of every paragraph (`a:p`) directly in a text body.
pub fn paragraphs(tx: &El) -> Vec<String> {
    tx.els()
        .filter(|e| e.local() == "p")
        .map(para_text)
        .collect()
}

fn para_level(p: &El) -> u8 {
    p.child("pPr")
        .and_then(|x| x.get("lvl"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// rPr of a run with spelling/dirty flags dropped (the text they described is gone).
fn clean_rpr(r: Option<&El>) -> Option<El> {
    let mut rpr = r.and_then(|r| r.child("rPr")).cloned()?;
    rpr.remove("dirty");
    rpr.remove("err");
    rpr.remove("smtClean");
    Some(rpr)
}

fn apply_style(rpr: &mut El, spec: &RunSpec) {
    let RunSpec::Styled {
        bold,
        italic,
        underline,
        size,
        color,
        font,
        ..
    } = spec
    else {
        return;
    };
    if let Some(b) = bold {
        rpr.set("b", if *b { "1" } else { "0" });
    }
    if let Some(i) = italic {
        rpr.set("i", if *i { "1" } else { "0" });
    }
    if let Some(u) = underline {
        rpr.set("u", if *u { "sng" } else { "none" });
    }
    if let Some(s) = size {
        rpr.set("sz", &((s * 100.0).round() as i64).to_string());
    }
    if let Some(c) = color {
        rpr.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "solidFill" | "gradFill" | "noFill" | "pattFill")));
        let fill = El::new("a:solidFill")
            .with_child(El::new("a:srgbClr").with_attr("val", c.trim_start_matches('#')));
        // Fills come first in CT_TextCharacterProperties (after a:ln).
        let pos = rpr
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() != "ln"))
            .unwrap_or(rpr.children.len());
        rpr.children.insert(pos, Node::El(fill));
    }
    if let Some(f) = font.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        rpr.children
            .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "latin" | "ea" | "cs")));
        // Typefaces follow the fills/effects/highlight in CT_TextCharacterProperties.
        let pos = rpr
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if matches!(e.local(), "sym" | "hlinkClick" | "hlinkMouseOver" | "rtl" | "extLst")))
            .unwrap_or(rpr.children.len());
        rpr.children
            .insert(pos, Node::El(El::new("a:ea").with_attr("typeface", f)));
        rpr.children
            .insert(pos, Node::El(El::new("a:latin").with_attr("typeface", f)));
    }
}

/// Runs for `text`: line breaks (`\n`, U+000B, U+000C) become `a:br` carrying the same properties.
fn runs_for(text: &str, rpr: Option<&El>, out: &mut Vec<Node>) {
    for (i, line) in text.split(['\n', '\u{b}', '\u{c}']).enumerate() {
        if i > 0 {
            let mut br = El::new("a:br");
            if let Some(r) = rpr {
                br.children.push(Node::El(r.clone()));
            }
            out.push(Node::El(br));
        }
        if line.is_empty() {
            continue;
        }
        let mut r = El::new("a:r");
        if let Some(rp) = rpr {
            r.children.push(Node::El(rp.clone()));
        }
        r.children.push(Node::El(El::new("a:t").with_text(line)));
        out.push(Node::El(r));
    }
}

fn build_para(template: Option<&El>, spec: &ParaSpec) -> El {
    let mut p = El::new("a:p");
    let mut ppr = template.and_then(|t| t.child("pPr")).cloned();
    if let Some(l) = spec.level() {
        let e = ppr.get_or_insert_with(|| El::new("a:pPr"));
        if l == 0 {
            e.remove("lvl");
        } else {
            e.set("lvl", &l.to_string());
        }
    }
    if let Some(b) = spec.bullet() {
        let e = ppr.get_or_insert_with(|| El::new("a:pPr"));
        e.children
            .retain(|n| !matches!(n, Node::El(c) if c.local().starts_with("bu")));
        if !b {
            e.set("marL", "0");
            e.set("indent", "0");
            // buNone follows lnSpc/spcBef/spcAft in CT_TextParagraphProperties.
            let pos = e
                .children
                .iter()
                .position(|n| matches!(n, Node::El(c) if matches!(c.local(), "tabLst" | "defRPr" | "extLst")))
                .unwrap_or(e.children.len());
            e.children.insert(pos, Node::El(El::new("a:buNone")));
        }
    }
    if let Some(pp) = ppr.filter(|e| !e.attrs.is_empty() || !e.children.is_empty()) {
        p.children.push(Node::El(pp));
    }
    let truns: Vec<&El> = template
        .map(|t| {
            t.els()
                .filter(|e| matches!(e.local(), "r" | "fld"))
                .collect()
        })
        .unwrap_or_default();
    let rpr_at = |i: usize| clean_rpr(truns.get(i).or(truns.last()).copied());
    let mut kids = vec![];
    match spec {
        ParaSpec::Full {
            runs: Some(runs), ..
        } => {
            for (i, rs) in runs.iter().enumerate() {
                let mut rpr = rpr_at(i);
                if matches!(rs, RunSpec::Styled { .. }) {
                    apply_style(rpr.get_or_insert_with(|| El::new("a:rPr")), rs);
                }
                runs_for(rs.text(), rpr.as_ref(), &mut kids);
            }
        }
        other => runs_for(&other.plain(), rpr_at(0).as_ref(), &mut kids),
    }
    p.children.extend(kids);
    if let Some(end) = template.and_then(|t| t.child("endParaRPr")) {
        let mut end = end.clone();
        end.remove("dirty");
        end.remove("err");
        p.children.push(Node::El(end));
    }
    p
}

/// Replaces every paragraph of `tx`. Paragraph i takes the properties of the original
/// paragraph i (or the last one with the requested level, or the last one); its runs take
/// the properties of the original paragraph's runs in order.
pub fn set_paragraphs(tx: &mut El, specs: &[ParaSpec]) {
    let old: Vec<El> = tx.els().filter(|e| e.local() == "p").cloned().collect();
    let pos = tx
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if e.local() == "p"))
        .unwrap_or(tx.children.len());
    tx.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "p"));
    let mut new = vec![];
    for (i, spec) in specs.iter().enumerate() {
        let tpl = match spec.level() {
            Some(l) if old.get(i).map(para_level) != Some(l) => old
                .iter()
                .rev()
                .find(|p| para_level(p) == l)
                .or(old.get(i))
                .or(old.last()),
            _ => old.get(i).or(old.last()),
        };
        new.push(Node::El(build_para(tpl, spec)));
    }
    if new.is_empty() {
        new.push(Node::El(El::new("a:p")));
    }
    let pos = pos.min(tx.children.len());
    for (k, n) in new.into_iter().enumerate() {
        tx.children.insert(pos + k, n);
    }
}

/// Find/replace inside one paragraph across adjacent runs. Returns the number of
/// replacements. A match spanning several runs is written into its first run (keeping
/// that run's properties); the matched remainder is removed from the following runs.
pub fn replace_in_para(p: &mut El, find: &str, replace: &str, all: bool) -> usize {
    if find.is_empty() {
        return 0;
    }
    let mut count = 0;
    // Groups of adjacent a:r children (any other element splits a group).
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut cur = vec![];
    for (i, n) in p.children.iter().enumerate() {
        match n {
            Node::El(e) if e.local() == "r" => cur.push(i),
            Node::El(_) if !cur.is_empty() => groups.push(std::mem::take(&mut cur)),
            _ => {}
        }
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    let mut remove: Vec<usize> = vec![];
    for g in groups {
        let mut texts: Vec<String> = g
            .iter()
            .map(|&i| match &p.children[i] {
                Node::El(e) => e.child("t").map(|t| t.text()).unwrap_or_default(),
                _ => String::new(),
            })
            .collect();
        let mut from = 0usize;
        loop {
            let joined: String = texts.concat();
            let Some(rel) = joined[from..].find(find) else {
                break;
            };
            let start = from + rel;
            let end = start + find.len();
            // Locate runs.
            let mut acc = 0;
            let mut s_run = (0, 0);
            let mut e_run = (0, 0);
            for (k, t) in texts.iter().enumerate() {
                let len = t.len();
                if start >= acc && start < acc + len {
                    s_run = (k, start - acc);
                }
                if end > acc && end <= acc + len {
                    e_run = (k, end - acc);
                }
                acc += len;
            }
            let (sk, so) = s_run;
            let (ek, eo) = e_run;
            if sk == ek {
                let t = &texts[sk];
                texts[sk] = format!("{}{}{}", &t[..so], replace, &t[eo..]);
            } else {
                let head = texts[sk][..so].to_string();
                texts[sk] = format!("{head}{replace}");
                for t in texts.iter_mut().take(ek).skip(sk + 1) {
                    t.clear();
                }
                texts[ek] = texts[ek][eo..].to_string();
            }
            count += 1;
            let consumed: usize =
                texts[..sk].iter().map(|t| t.len()).sum::<usize>() + so + replace.len();
            from = consumed;
            if !all {
                break;
            }
        }
        for (k, &i) in g.iter().enumerate() {
            if let Node::El(e) = &mut p.children[i] {
                let old = e.child("t").map(|t| t.text()).unwrap_or_default();
                if old == texts[k] {
                    continue;
                }
                if texts[k].is_empty() {
                    remove.push(i);
                    continue;
                }
                if let Some(rpr) = e.child_mut("rPr") {
                    rpr.remove("err");
                    rpr.remove("dirty");
                }
                if let Some(t) = e.child_mut("t") {
                    t.set_text(&texts[k]);
                }
            }
        }
        if count > 0 && !all {
            break;
        }
    }
    remove.sort_unstable();
    for i in remove.into_iter().rev() {
        p.children.remove(i);
    }
    count
}

/// Find/replace in every paragraph of a text body.
pub fn replace_in_body(tx: &mut El, find: &str, replace: &str, all: bool) -> usize {
    let mut n = 0;
    for p in tx.els_mut().filter(|e| e.local() == "p") {
        n += replace_in_para(p, find, replace, all);
        if n > 0 && !all {
            break;
        }
    }
    n
}

/// Every text body in a shape element (the shape's own, table cells, group members).
pub fn bodies_mut<'a>(e: &'a mut El, out: &mut Vec<&'a mut El>) {
    if e.local() == "txBody" {
        out.push(e);
        return;
    }
    for c in e.els_mut() {
        bodies_mut(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::xml;

    fn p(x: &str) -> El {
        xml::parse(x.as_bytes()).unwrap().root
    }

    #[test]
    fn replace_across_split_runs_keeps_first_run_props() {
        let mut para = p(
            r#"<a:p xmlns:a="a"><a:r><a:rPr b="1"/><a:t>Q3 Busi</a:t></a:r><a:r><a:rPr i="1" err="1"/><a:t>ness Review</a:t></a:r></a:p>"#,
        );
        assert_eq!(replace_in_para(&mut para, "Business", "Commerce", true), 1);
        assert_eq!(para_text(&para), "Q3 Commerce Review");
        let runs: Vec<&El> = para.els().filter(|e| e.local() == "r").collect();
        assert_eq!(runs[0].child("t").unwrap().text(), "Q3 Commerce");
        assert_eq!(runs[0].child("rPr").unwrap().get("b"), Some("1"));
        assert_eq!(runs[1].child("t").unwrap().text(), " Review");
        assert_eq!(runs[1].child("rPr").unwrap().get("err"), None);
    }

    #[test]
    fn replace_removes_fully_consumed_runs_and_handles_unicode() {
        let mut para = p(
            r#"<a:p xmlns:a="a"><a:r><a:t>Báo </a:t></a:r><a:r><a:t>cáo</a:t></a:r><a:r><a:t> quý</a:t></a:r></a:p>"#,
        );
        assert_eq!(
            replace_in_para(&mut para, "Báo cáo quý", "四半期報告", true),
            1
        );
        assert_eq!(para.els().filter(|e| e.local() == "r").count(), 1);
        assert_eq!(para_text(&para), "四半期報告");
    }

    #[test]
    fn set_paragraphs_keeps_ppr_and_rpr() {
        let mut tx = p(
            r#"<p:txBody xmlns:p="p" xmlns:a="a"><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr sz="2400" b="1" dirty="0"/><a:t>Old</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#,
        );
        set_paragraphs(
            &mut tx,
            &[
                ParaSpec::Text("Mới — 新しい".into()),
                ParaSpec::Text("Second\nline".into()),
            ],
        );
        let ps: Vec<&El> = tx.els().filter(|e| e.local() == "p").collect();
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].child("pPr").unwrap().get("algn"), Some("ctr"));
        let r = ps[0].child("r").unwrap();
        assert_eq!(r.child("rPr").unwrap().get("sz"), Some("2400"));
        assert_eq!(r.child("rPr").unwrap().get("dirty"), None);
        assert_eq!(paragraphs(&tx), vec!["Mới — 新しい", "Second\nline"]);
        assert_eq!(tx.els().next().unwrap().local(), "bodyPr");
    }
}
