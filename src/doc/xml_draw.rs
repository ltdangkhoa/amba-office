//! Pictures, shapes and text boxes as `w:drawing` (`wp:inline` and `wp:anchor`).

use std::fmt::Write as _;

use super::draw::{Content, Drawn, Float};
use super::model::Para;
use super::xml::esc;
use super::xml_body::{body, Part};

const NS: &str =
    "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
                  xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
                  xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
                  xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"";

/// Text boxes inside text boxes are not drawn; Word has none.
const MAX_NEST: u8 = 1;

/// The runs for an object character: a picture, a floating shape, or nothing when the file
/// has no readable drawing for it. `rp` is the run's `w:rPr`.
pub(super) fn object(
    w: &mut Part<'_>,
    cp: u32,
    inline: bool,
    pic: Option<u32>,
    rp: &str,
    out: &mut String,
) {
    let m = w.m;
    let run = |inner: &str, out: &mut String| {
        out.push_str("<w:r>");
        if !rp.is_empty() {
            let _ = write!(out, "<w:rPr>{rp}</w:rPr>");
        }
        out.push_str(inner);
        out.push_str("</w:r>");
    };
    if inline {
        let Some(d) = pic.and_then(|loc| m.art.inline(loc)) else {
            return;
        };
        if let Content::Metafile(ext, why) = &d.content {
            run(
                &format!("<w:t>[{} picture ({})]</w:t>", ext.to_uppercase(), esc(why)),
                out,
            );
            return;
        }
        let id = w.next_id();
        let extent = format!("<wp:extent cx=\"{}\" cy=\"{}\"/>", d.w, d.h);
        let graphic = graphic(w, &d, id);
        run(
            &format!(
                "<w:drawing {NS}><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">{extent}{}{graphic}</wp:inline></w:drawing>",
                doc_pr(id, &d)
            ),
            out,
        );
        return;
    }
    if w.nest >= MAX_NEST {
        return;
    }
    let (floats, at) = match w.kind {
        "main" => (&m.art.main, cp),
        "headers" => {
            let start = m
                .stories
                .iter()
                .find(|s| s.kind == "headers")
                .map_or(0, |s| s.cp.start);
            (&m.art.header, cp.wrapping_sub(start))
        }
        _ => return,
    };
    for f in floats.get(&at).into_iter().flatten() {
        let xml = anchor(w, f);
        run(&format!("<w:drawing {NS}>{xml}</w:drawing>"), out);
    }
}

fn doc_pr(id: u32, d: &Drawn) -> String {
    let descr = if d.descr.is_empty() {
        String::new()
    } else {
        format!(" descr=\"{}\"", esc(&d.descr))
    };
    format!("<wp:docPr id=\"{id}\" name=\"{}\"{descr}/>", esc(&d.name))
}

/// `wp:align` when the shape is aligned, else `wp:posOffset`.
fn offset(align: Option<&str>, emu: i64) -> String {
    match align {
        Some(a) => format!("<wp:align>{a}</wp:align>"),
        None => format!("<wp:posOffset>{emu}</wp:posOffset>"),
    }
}

fn anchor(w: &mut Part<'_>, f: &Float) -> String {
    let (p, d) = (&f.place, &f.drawn);
    let id = w.next_id();
    let wrap = match p.wrap {
        "wrapSquare" | "wrapTight" | "wrapThrough" => {
            format!("<wp:{} wrapText=\"{}\"/>", p.wrap, p.wrap_text)
        }
        other => format!("<wp:{other}/>"),
    };
    // Word's default distance from the text is 0.125 in at the sides.
    let (dist_lr, dist_tb) = if p.wrap == "wrapNone" {
        (0, 0)
    } else {
        (114_300, 0)
    };
    let graphic = graphic(w, d, id);
    format!(
        "<wp:anchor distT=\"{dist_tb}\" distB=\"{dist_tb}\" distL=\"{dist_lr}\" distR=\"{dist_lr}\" simplePos=\"0\" relativeHeight=\"{}\" behindDoc=\"{}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">\
         <wp:simplePos x=\"0\" y=\"0\"/>\
         <wp:positionH relativeFrom=\"{}\">{}</wp:positionH>\
         <wp:positionV relativeFrom=\"{}\">{}</wp:positionV>\
         <wp:extent cx=\"{}\" cy=\"{}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap}{}<wp:cNvGraphicFramePr/>{graphic}</wp:anchor>",
        251_658_240 + p.z,
        u8::from(p.behind),
        p.h_rel,
        offset(p.h_align, p.x),
        p.v_rel,
        offset(p.v_align, p.y),
        d.w,
        d.h,
        doc_pr(id, d)
    )
}

/// `<a:graphic>` of a drawing; a picture's relationship is `rIdP<media number>`.
fn graphic(w: &mut Part<'_>, d: &Drawn, id: u32) -> String {
    let name = esc(&d.name);
    let descr = esc(&d.descr);
    match &d.content {
        Content::Picture { media, crop, sp_pr } => {
            if !w.pics.contains(media) {
                w.pics.push(*media);
            }
            let [l, t, r, b] = crop;
            let src = if crop.iter().any(|c| *c > 0) {
                format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
            } else {
                String::new()
            };
            format!(
                "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
                 <pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                 <pic:blipFill><a:blip r:embed=\"rIdP{}\"/>{src}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                 <pic:spPr>{sp_pr}</pic:spPr></pic:pic></a:graphicData></a:graphic>",
                media + 1
            )
        }
        Content::Shape { sp_pr } => wsp(sp_pr, "", "<wps:bodyPr/>"),
        Content::TextBox {
            sp_pr,
            body_pr,
            story,
        } => {
            let m = w.m;
            let paras: &[Para] = story
                .and_then(|(slot, i)| m.art.boxes[slot].get(i))
                .map_or(&[], Vec::as_slice);
            let mut inner = String::new();
            w.nest += 1;
            body(w, paras, None, &mut inner);
            w.nest -= 1;
            if !inner.ends_with("</w:p>") {
                inner.push_str("<w:p/>");
            }
            let txbx = format!("<wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx>");
            wsp(sp_pr, &txbx, body_pr)
        }
        Content::Metafile(ext, why) => {
            let sp_pr = format!(
                "<a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
                 <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
                 <a:solidFill><a:srgbClr val=\"F2F2F2\"/></a:solidFill>\
                 <a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"A6A6A6\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln>",
                d.w, d.h
            );
            let txbx = format!(
                "<wps:txbx><w:txbxContent><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r>\
                 <w:rPr><w:color w:val=\"7F7F7F\"/></w:rPr><w:t>{} picture ({})</w:t></w:r></w:p></w:txbxContent></wps:txbx>",
                ext.to_uppercase(),
                esc(why)
            );
            wsp(&sp_pr, &txbx, "<wps:bodyPr anchor=\"ctr\"/>")
        }
    }
}

fn wsp(sp_pr: &str, txbx: &str, body_pr: &str) -> String {
    let tx = if txbx.is_empty() { "" } else { " txBox=\"1\"" };
    format!(
        "<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
         <wps:wsp><wps:cNvSpPr{tx}/><wps:spPr>{sp_pr}</wps:spPr>{txbx}{body_pr}</wps:wsp></a:graphicData></a:graphic>"
    )
}
