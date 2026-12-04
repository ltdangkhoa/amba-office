//! Run and paragraph properties, the styles, numbering and core-properties parts.

use std::fmt::Write as _;

use super::lists::Level;
use super::model::Model;
use super::sprm::{Brc, Chp, Pap};
use super::stsh::Kind;

pub(super) const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub(super) const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
pub(super) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(super) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}

pub(super) fn on(name: &str, v: Option<bool>, out: &mut String) {
    match v {
        Some(true) => {
            let _ = write!(out, "<w:{name}/>");
        }
        Some(false) => {
            let _ = write!(out, "<w:{name} w:val=\"0\"/>");
        }
        None => {}
    }
}

pub(super) fn rpr(m: &Model, c: &Chp) -> String {
    let mut s = String::new();
    if let Some(i) = c
        .istd
        .filter(|i| *i != 10 && m.stsh.get(*i).is_some_and(|s| s.kind == Kind::Char))
    {
        let _ = write!(s, "<w:rStyle w:val=\"{}\"/>", m.stsh.id(i));
    }
    let font = |f: Option<u16>| {
        f.and_then(|f| m.fonts.get(f as usize))
            .filter(|n| !n.is_empty())
            .map(|n| esc(n))
    };
    let (a, ea, cs) = (font(c.font_ascii), font(c.font_ea), font(c.font_cs));
    if a.is_some() || ea.is_some() || cs.is_some() {
        s.push_str("<w:rFonts");
        if let Some(a) = &a {
            let _ = write!(s, " w:ascii=\"{a}\" w:hAnsi=\"{a}\"");
        }
        if let Some(ea) = &ea {
            let _ = write!(s, " w:eastAsia=\"{ea}\"");
        }
        if let Some(cs) = &cs {
            let _ = write!(s, " w:cs=\"{cs}\"");
        }
        s.push_str("/>");
    }
    on("b", c.bold, &mut s);
    on("i", c.italic, &mut s);
    on("caps", c.caps, &mut s);
    on("smallCaps", c.small_caps, &mut s);
    on("strike", c.strike, &mut s);
    on("dstrike", c.dstrike, &mut s);
    on("outline", c.outline, &mut s);
    on("shadow", c.shadow, &mut s);
    on("vanish", c.vanish, &mut s);
    if let Some(col) = &c.color {
        let _ = write!(s, "<w:color w:val=\"{col}\"/>");
    }
    if let Some(sp) = c.spacing {
        let _ = write!(s, "<w:spacing w:val=\"{sp}\"/>");
    }
    if let Some(sz) = c.size {
        let _ = write!(s, "<w:sz w:val=\"{sz}\"/><w:szCs w:val=\"{sz}\"/>");
    }
    if let Some(h) = c.highlight.and_then(highlight) {
        let _ = write!(s, "<w:highlight w:val=\"{h}\"/>");
    }
    if let Some(u) = c.underline {
        let _ = write!(s, "<w:u w:val=\"{}\"/>", underline(u));
    }
    if let Some(f) = &c.shading {
        let _ = write!(
            s,
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{f}\"/>"
        );
    }
    match c.vert {
        Some(1) => s.push_str("<w:vertAlign w:val=\"superscript\"/>"),
        Some(2) => s.push_str("<w:vertAlign w:val=\"subscript\"/>"),
        _ => {}
    }
    s
}

fn highlight(i: u8) -> Option<&'static str> {
    const T: [&str; 17] = [
        "",
        "black",
        "blue",
        "cyan",
        "green",
        "magenta",
        "red",
        "yellow",
        "white",
        "darkBlue",
        "darkCyan",
        "darkGreen",
        "darkMagenta",
        "darkRed",
        "darkYellow",
        "darkGray",
        "lightGray",
    ];
    T.get(i as usize).copied().filter(|s| !s.is_empty())
}

fn underline(k: u8) -> &'static str {
    match k {
        0 => "none",
        2 => "words",
        3 => "double",
        4 => "dotted",
        6 => "thick",
        7 => "dash",
        9 => "dotDash",
        10 => "dotDotDash",
        11 => "wave",
        _ => "single",
    }
}

pub(super) fn border(name: &str, b: &Option<Brc>) -> String {
    let Some(b) = b else { return String::new() };
    let kind = match b.kind {
        0 => "nil",
        2 => "thick",
        3 => "double",
        6 => "dotted",
        7 => "dashed",
        8 => "dotDash",
        9 => "dotDotDash",
        10 => "triple",
        22 => "dashSmallGap",
        _ => "single",
    };
    format!(
        "<w:{name} w:val=\"{kind}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"/>",
        b.width, b.space, b.color
    )
}

pub(super) fn ppr(m: &Model, istd: Option<u16>, p: &Pap) -> String {
    let mut s = String::new();
    if let Some(i) = istd.filter(|i| *i != 0) {
        let _ = write!(s, "<w:pStyle w:val=\"{}\"/>", m.stsh.id(i));
    }
    on("keepNext", p.keep_next, &mut s);
    on("keepLines", p.keep, &mut s);
    on("pageBreakBefore", p.page_break_before, &mut s);
    if !p.in_table {
        s.push_str(&p.frame.xml());
    }
    on("widowControl", p.widow, &mut s);
    if let Some(ilfo) = p.ilfo {
        if ilfo == 0 || ilfo as usize > m.lfos.len() {
            if ilfo == 0 {
                s.push_str("<w:numPr><w:numId w:val=\"0\"/></w:numPr>");
            }
        } else {
            let _ = write!(
                s,
                "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{ilfo}\"/></w:numPr>",
                p.ilvl.unwrap_or(0).min(8)
            );
        }
    }
    if let Some(f) = &p.shading {
        let _ = write!(
            s,
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{f}\"/>"
        );
    }
    if !p.tabs.is_empty() {
        s.push_str("<w:tabs>");
        for t in &p.tabs {
            let kind = ["left", "center", "right", "decimal", "bar"]
                .get(t.kind as usize)
                .copied()
                .unwrap_or("clear");
            let leader = ["none", "dot", "hyphen", "underscore", "heavy", "middleDot"]
                .get(t.leader as usize)
                .copied()
                .unwrap_or("none");
            let _ = write!(
                s,
                "<w:tab w:val=\"{kind}\" w:leader=\"{leader}\" w:pos=\"{}\"/>",
                t.pos
            );
        }
        s.push_str("</w:tabs>");
    }
    let auto = [p.before_auto, p.after_auto];
    if p.before.is_some()
        || p.after.is_some()
        || p.line.is_some()
        || auto.iter().any(|a| a.is_some())
    {
        s.push_str("<w:spacing");
        if let Some(b) = p.before {
            let _ = write!(s, " w:before=\"{b}\"");
        }
        if let Some(on) = p.before_auto {
            let _ = write!(s, " w:beforeAutospacing=\"{}\"", u8::from(on));
        }
        if let Some(a) = p.after {
            let _ = write!(s, " w:after=\"{a}\"");
        }
        if let Some(on) = p.after_auto {
            let _ = write!(s, " w:afterAutospacing=\"{}\"", u8::from(on));
        }
        if let Some((line, mult)) = p.line {
            let (v, rule) = if mult != 0 {
                (line as i32, "auto")
            } else if line < 0 {
                (-(line as i32), "exact")
            } else {
                (line as i32, "atLeast")
            };
            let _ = write!(s, " w:line=\"{v}\" w:lineRule=\"{rule}\"");
        }
        s.push_str("/>");
    }
    if p.ind_left.is_some() || p.ind_right.is_some() || p.ind_first.is_some() {
        s.push_str("<w:ind");
        if let Some(l) = p.ind_left {
            let _ = write!(s, " w:left=\"{l}\"");
        }
        if let Some(r) = p.ind_right {
            let _ = write!(s, " w:right=\"{r}\"");
        }
        match p.ind_first {
            Some(f) if f < 0 => {
                let _ = write!(s, " w:hanging=\"{}\"", -(f as i32));
            }
            Some(f) => {
                let _ = write!(s, " w:firstLine=\"{f}\"");
            }
            None => {}
        }
        s.push_str("/>");
    }
    on("contextualSpacing", p.contextual, &mut s);
    if let Some(jc) = p.jc {
        let v = match jc {
            1 => "center",
            2 => "right",
            3 => "both",
            4 => "distribute",
            _ => "left",
        };
        let _ = write!(s, "<w:jc w:val=\"{v}\"/>");
    }
    if let Some(o) = p.outline.filter(|o| *o < 9) {
        let _ = write!(s, "<w:outlineLvl w:val=\"{o}\"/>");
    }
    s
}

/// `word/fontTable.xml`: each named font with its family, pitch, panose and alternative name,
/// which the layout uses to stand in a face of the same kind for a missing font.
pub(super) fn font_table(m: &Model) -> String {
    const FAMILY: [&str; 6] = ["auto", "roman", "swiss", "modern", "script", "decorative"];
    const PITCH: [&str; 3] = ["default", "fixed", "variable"];
    let mut s = format!("{HEAD}<w:fonts xmlns:w=\"{W}\">");
    let mut seen = Vec::new();
    for (name, k) in m.fonts.iter().zip(&m.font_kinds) {
        if name.is_empty() || seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let _ = write!(s, "<w:font w:name=\"{}\">", esc(name));
        if let Some(a) = &k.alt {
            let _ = write!(s, "<w:altName w:val=\"{}\"/>", esc(a));
        }
        if k.panose.iter().any(|b| *b != 0) {
            let hex: String = k.panose.iter().map(|b| format!("{b:02X}")).collect();
            let _ = write!(s, "<w:panose1 w:val=\"{hex}\"/>");
        }
        let family = FAMILY.get(k.family as usize).unwrap_or(&"auto");
        let pitch = PITCH.get(k.pitch as usize).unwrap_or(&"default");
        let _ = write!(
            s,
            "<w:family w:val=\"{family}\"/><w:pitch w:val=\"{pitch}\"/></w:font>"
        );
    }
    s.push_str("</w:fonts>");
    s
}

pub(super) fn styles(m: &Model) -> String {
    let font = m
        .fonts
        .get(m.stsh.default_fonts[0] as usize)
        .filter(|n| !n.is_empty())
        .map(|n| esc(n))
        .unwrap_or_else(|| "Times New Roman".into());
    let mut s = format!(
        "{HEAD}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"{font}\" w:cs=\"{font}\"/>\
         <w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>"
    );
    for st in m.stsh.styles.iter().flatten() {
        let kind = match st.kind {
            Kind::Para => "paragraph",
            Kind::Char => "character",
            Kind::Table => "table",
            Kind::List => "numbering",
        };
        let id = m.stsh.id(st.istd);
        let default = matches!(st.sti, 0 | 65 | 105 | 107) && st.istd < 15;
        let _ = write!(
            s,
            "<w:style w:type=\"{kind}\"{} w:styleId=\"{id}\"><w:name w:val=\"{}\"/>",
            if default { " w:default=\"1\"" } else { "" },
            esc(&builtin_name(st.sti, &st.name))
        );
        if let Some(b) = st.base.filter(|b| m.stsh.get(*b).is_some()) {
            let _ = write!(s, "<w:basedOn w:val=\"{}\"/>", m.stsh.id(b));
        }
        if let Some(n) = st.next.filter(|n| m.stsh.get(*n).is_some()) {
            let _ = write!(s, "<w:next w:val=\"{}\"/>", m.stsh.id(n));
        }
        if st.sti <= 9 || st.kind == Kind::Para {
            s.push_str("<w:qFormat/>");
        }
        if matches!(st.kind, Kind::Para | Kind::Table) {
            let mut pap = m.stsh.own_pap(st);
            if (1..=9).contains(&st.sti) && pap.outline.is_none() {
                pap.outline = Some((st.sti - 1) as u8);
            }
            let pp = ppr(m, None, &pap);
            if !pp.is_empty() {
                let _ = write!(s, "<w:pPr>{pp}</w:pPr>");
            }
        }
        if st.kind != Kind::List {
            let rp = rpr(
                m,
                &Chp {
                    istd: None,
                    ..m.stsh.own_chp(st)
                },
            );
            if !rp.is_empty() {
                let _ = write!(s, "<w:rPr>{rp}</w:rPr>");
            }
        }
        s.push_str("</w:style>");
    }
    s.push_str("</w:styles>");
    s
}

/// docx names of the built-in styles (Word matches them case-insensitively).
fn builtin_name(sti: u16, name: &str) -> String {
    match sti {
        0 => "Normal".into(),
        1..=9 => format!("heading {sti}"),
        65 => "Default Paragraph Font".into(),
        105 => "Normal Table".into(),
        107 => "No List".into(),
        _ => name.split(',').next().unwrap_or(name).to_string(),
    }
}

/// Level text: placeholders become `%1`..`%9`; common Symbol and Wingdings private-use
/// bullets become their Unicode look-alikes, others stay in the private-use area as Word
/// writes them (the layout maps those, while the ASCII letter beneath would show as text).
fn level_text(l: &Level) -> String {
    let mut s = String::new();
    for &u in &l.text {
        match u {
            0..=8 => {
                let _ = write!(s, "%{}", u + 1);
            }
            0xF0B7 => s.push('\u{2022}'),
            0xF0A7 => s.push('\u{25AA}'),
            0xF0D8 => s.push('\u{27A2}'),
            0xF0FC => s.push('\u{2713}'),
            u => s.push(char::from_u32(u as u32).unwrap_or('\u{FFFD}')),
        }
    }
    s
}

/// One `<w:lvl>` of a list or of a list override.
fn level_xml(m: &Model, i: usize, l: &super::lists::Level) -> String {
    let mut s = String::new();
    let suff = match l.follow {
        1 => "<w:suff w:val=\"space\"/>",
        2 => "<w:suff w:val=\"nothing\"/>",
        _ => "",
    };
    let jc = ["left", "center", "right"]
        .get(l.jc as usize)
        .copied()
        .unwrap_or("left");
    let _ = write!(
        s,
        "<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{}\"/>{suff}<w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"{jc}\"/>",
        l.start,
        super::lists::nfc_name(l.nfc),
        esc(&level_text(l))
    );
    let mut pap = Pap::default();
    pap.apply(&l.papx);
    let pp = ppr(m, None, &pap);
    if !pp.is_empty() {
        let _ = write!(s, "<w:pPr>{pp}</w:pPr>");
    }
    let mut chp = Chp::default();
    chp.apply(&l.chpx, &Chp::default());
    let rp = rpr(m, &chp);
    if !rp.is_empty() {
        let _ = write!(s, "<w:rPr>{rp}</w:rPr>");
    }
    s.push_str("</w:lvl>");
    s
}

pub(super) fn numbering(m: &Model) -> Option<String> {
    if m.lfos.is_empty() {
        return None;
    }
    let mut s = format!("{HEAD}<w:numbering xmlns:w=\"{W}\">");
    for (a, list) in m.lists.iter().enumerate() {
        let _ = write!(
            s,
            "<w:abstractNum w:abstractNumId=\"{a}\"><w:multiLevelType w:val=\"{}\"/>",
            if list.levels.len() == 1 {
                "singleLevel"
            } else {
                "hybridMultilevel"
            }
        );
        for (i, l) in list.levels.iter().enumerate() {
            s.push_str(&level_xml(m, i, l));
        }
        s.push_str("</w:abstractNum>");
    }
    for (j, lfo) in m.lfos.iter().enumerate() {
        let Some(a) = m.lists.iter().position(|l| l.lsid == lfo.lsid) else {
            continue;
        };
        let _ = write!(
            s,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{a}\"/>",
            j + 1
        );
        for (lvl, start) in &lfo.starts {
            let _ = write!(s, "<w:lvlOverride w:ilvl=\"{lvl}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride>");
        }
        for (lvl, l) in &lfo.levels {
            let _ = write!(
                s,
                "<w:lvlOverride w:ilvl=\"{lvl}\">{}</w:lvlOverride>",
                level_xml(m, *lvl as usize, l)
            );
        }
        s.push_str("</w:num>");
    }
    s.push_str("</w:numbering>");
    Some(s)
}

pub(super) fn core(title: Option<&str>, author: Option<&str>) -> String {
    let tag = |t: &str, v: Option<&str>| {
        v.filter(|v| !v.is_empty())
            .map(|v| format!("<{t}>{}</{t}>", esc(v)))
            .unwrap_or_default()
    };
    format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{}{}</cp:coreProperties>",
        tag("dc:title", title),
        tag("dc:creator", author)
    )
}
