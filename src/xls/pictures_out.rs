//! The xlsx drawing parts of the pictures read from a `.xls` (`xl/drawings/drawingN.xml`, its
//! relationships, `xl/media/*` and the embedded charts' `xl/charts/chartN.xml`).

use std::fmt::Write as _;

use super::pictures::{Corner, Media, Picture, ShapeBody, Shown};
use super::sheet::Sheet;
use crate::odraw::to_dml;
use crate::xlsx_pack::{esc, Extras, REL_NS};

const EMU_PX: f64 = 9525.0;
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const DML_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// The drawing relationship id of the sheet's chart `index`.
fn chart_rid(index: usize) -> String {
    format!("rIdC{}", index + 1)
}

/// Width of a column in pixels at the sheet's column settings.
pub(super) fn col_px(sheet: &Sheet, col: u16) -> f64 {
    if let Some(c) = sheet
        .cols
        .iter()
        .find(|c| (c.first..=c.last).contains(&col))
    {
        return if c.hidden {
            0.0
        } else {
            (f64::from(c.width) / 256.0 * 7.0).round()
        };
    }
    sheet
        .default_col_width
        .map_or(64.0, |w| f64::from(w) * 7.0 + 5.0)
}

/// Height of a row in pixels.
pub(super) fn row_px(sheet: &Sheet, row: u16) -> f64 {
    let twips = match sheet.rows.get(&u32::from(row)) {
        Some(r) if r.hidden => return 0.0,
        Some(r) if r.height > 0 => f64::from(r.height),
        _ => sheet.default_row_height.map_or(255.0, f64::from),
    };
    twips / 20.0 * 96.0 / 72.0
}

/// `xdr:from` or `xdr:to`: the cell and the offset into it in EMU.
fn corner(sheet: &Sheet, tag: &str, (col, dx): Corner, (row, dy): Corner) -> String {
    let x = f64::from(dx.min(1023)) / 1024.0 * col_px(sheet, col) * EMU_PX;
    let y = f64::from(dy.min(255)) / 256.0 * row_px(sheet, row) * EMU_PX;
    format!(
        "<xdr:{tag}><xdr:col>{col}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:{tag}>",
        x as i64, y as i64
    )
}

/// Size of the anchor box in EMU.
fn extent(sheet: &Sheet, p: &Picture) -> (i64, i64) {
    let ((c0, dx0), (r0, dy0)) = p.from;
    let ((c1, dx1), (r1, dy1)) = p.to;
    let x = |c: u16, d: u16| -> f64 {
        (0..c).map(|i| col_px(sheet, i)).sum::<f64>()
            + f64::from(d.min(1023)) / 1024.0 * col_px(sheet, c)
    };
    let y = |r: u16, d: u16| -> f64 {
        (0..r).map(|i| row_px(sheet, i)).sum::<f64>()
            + f64::from(d.min(255)) / 256.0 * row_px(sheet, r)
    };
    let w = (x(c1, dx1) - x(c0, dx0)).max(0.0);
    let h = (y(r1, dy1) - y(r0, dy0)).max(0.0);
    ((w * EMU_PX) as i64, (h * EMU_PX) as i64)
}

/// A text box or simple shape: `xdr:sp` (`xdr:cxnSp` for a line) with its text.
fn shape(id: usize, name: &str, descr: &str, b: &ShapeBody, [x, y, cx, cy]: [i64; 4]) -> String {
    let xfrm = format!(
        "<a:xfrm{}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>",
        b.xfrm_attrs
    );
    if b.line {
        return format!(
            "<xdr:cxnSp macro=\"\"><xdr:nvCxnSpPr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr><xdr:spPr>{xfrm}{}</xdr:spPr></xdr:cxnSp>",
            b.props
        );
    }
    let tx = b.text.as_ref().map_or(String::new(), |t| {
        let algn = match t.h_align {
            2 => "ctr",
            3 => "r",
            4 => "just",
            _ => "l",
        };
        let mut body = b.body_pr.clone();
        if let Some(v) = match t.v_align {
            1 => Some("t"),
            2 => Some("ctr"),
            3 => Some("b"),
            _ => None,
        } {
            for old in ["anchor=\"t\"", "anchor=\"ctr\"", "anchor=\"b\""] {
                body = body.replace(old, &format!("anchor=\"{v}\""));
            }
        }
        let paras: String = t
            .text
            .split(['\n', '\r'])
            .map(|line| {
                let run = if line.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<a:r><a:rPr lang=\"en-US\" sz=\"1000\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill><a:latin typeface=\"Arial\"/></a:rPr><a:t>{}</a:t></a:r>",
                        esc(line)
                    )
                };
                format!("<a:p><a:pPr algn=\"{algn}\"/>{run}</a:p>")
            })
            .collect();
        format!("<xdr:txBody>{body}<a:lstStyle/>{paras}</xdr:txBody>")
    });
    let tx_box = if b.text.is_some() { " txBox=\"1\"" } else { "" };
    format!(
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><xdr:cNvSpPr{tx_box}/></xdr:nvSpPr><xdr:spPr>{xfrm}{}</xdr:spPr>{tx}</xdr:sp>",
        b.props
    )
}

fn anchored(sheet: &Sheet, p: &Picture, body: &str) -> String {
    format!(
        "<xdr:twoCellAnchor editAs=\"oneCell\">{}{}{body}<xdr:clientData/></xdr:twoCellAnchor>",
        corner(sheet, "from", p.from.0, p.from.1),
        corner(sheet, "to", p.to.0, p.to.1),
    )
}

/// One drawing object; `rect` is its box (the anchor's for a top-level object, in its
/// group's space for a member), `top` whether it is anchored itself.
struct Obj<'a> {
    name: &'a str,
    descr: &'a str,
    shown: &'a Shown,
    rect: [i64; 4],
    top: bool,
}

/// The object's element; `next` is the last id given.
fn object(next: &mut usize, o: &Obj<'_>, rid: &dyn Fn(usize) -> String) -> String {
    *next += 1;
    let id = *next;
    let (name, descr) = (esc(o.name), esc(o.descr));
    let [x, y, cx, cy] = o.rect;
    let xfrm = if o.top {
        String::new()
    } else {
        format!("<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>")
    };
    match o.shown {
            Shown::Shape(b) => shape(id, &name, &descr, b, o.rect),
            Shown::Group(space, members) => {
                let mut s = format!(
                    "<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>{}</xdr:grpSpPr>",
                    to_dml::group_xfrm(o.rect, *space)
                );
                for m in members {
                    let member = Obj {
                        name: &m.name,
                        descr: "",
                        shown: &m.shown,
                        rect: m.rect,
                        top: false,
                    };
                    s.push_str(&object(next, &member, rid));
                }
                s.push_str("</xdr:grpSp>");
                s
            }
            Shown::Chart(c) => format!(
                "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
                 <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"{CHART_NS}\">\
                 <c:chart xmlns:c=\"{CHART_NS}\" r:id=\"{}\"/></a:graphicData></a:graphic></xdr:graphicFrame>",
                chart_rid(*c)
            ),
            Shown::File(m) => format!(
                "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{descr}\"/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr>\
                 <xdr:blipFill><a:blip r:embed=\"{}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
                 <xdr:spPr>{xfrm}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>",
                rid(*m)
            ),
            Shown::Placeholder(ext, why) => format!(
                "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{ext} picture ({why})\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
                 <xdr:spPr>{xfrm}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"F2F2F2\"/></a:solidFill>\
                 <a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"A6A6A6\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln></xdr:spPr>\
                 <xdr:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"1200\"><a:solidFill><a:srgbClr val=\"7F7F7F\"/></a:solidFill></a:rPr>\
                 <a:t>{} picture ({why})</a:t></a:r></a:p></xdr:txBody></xdr:sp>",
                ext.to_uppercase(),
                why = esc(why)
            ),
    }
}

/// The drawing part of a sheet; `rid` maps a media index to its relationship id.
fn drawing(sheet: &Sheet, rid: &dyn Fn(usize) -> String) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"{DRAWING_NS}\" xmlns:a=\"{DML_NS}\" xmlns:r=\"{REL_NS}\">"
    );
    let mut next = 1;
    for p in &sheet.pictures {
        let (cx, cy) = extent(sheet, p);
        let top = Obj {
            name: &p.name,
            descr: &p.descr,
            shown: &p.shown,
            rect: [0, 0, cx, cy],
            top: true,
        };
        let body = object(&mut next, &top, rid);
        s.push_str(&anchored(sheet, p, &body));
    }
    s.push_str("</xdr:wsDr>");
    s
}

/// The media files a picture shows, members of groups included.
fn files_of(shown: &Shown, out: &mut Vec<usize>) {
    match shown {
        Shown::File(m) => out.push(*m),
        Shown::Group(_, members) => members.iter().for_each(|m| files_of(&m.shown, out)),
        Shown::Placeholder(..) | Shown::Shape(_) | Shown::Chart(_) => {}
    }
}

/// Drawing parts, relationships, media, charts and content types for every sheet with
/// pictures; `palette` is the workbook's, for the charts' automatic colours.
pub fn parts(sheets: &[Sheet], media: &[Media], palette: &[u32]) -> Extras {
    let mut out = Extras::default();
    let mut used = vec![false; media.len()];
    let mut n = 0;
    let mut charts = 0;
    for (i, sheet) in sheets.iter().enumerate() {
        if sheet.pictures.is_empty() {
            continue;
        }
        n += 1;
        let files: Vec<usize> = {
            let mut v = Vec::new();
            for p in &sheet.pictures {
                files_of(&p.shown, &mut v);
            }
            v.sort_unstable();
            v.dedup();
            v
        };
        for m in &files {
            used[*m] = true;
        }
        let rid = |m: usize| format!("rId{}", files.iter().position(|f| *f == m).unwrap_or(0) + 1);
        out.parts.push((
            format!("xl/drawings/drawing{n}.xml"),
            drawing(sheet, &rid).into_bytes(),
        ));
        let mut rels = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        );
        for m in &files {
            let _ = write!(
                rels,
                "<Relationship Id=\"{}\" Type=\"{REL_NS}/image\" Target=\"../media/image{}.{}\"/>",
                rid(*m),
                m + 1,
                media[*m].ext
            );
        }
        for p in &sheet.pictures {
            let Shown::Chart(c) = p.shown else { continue };
            let Some(chart) = sheet.objects.charts.get(c) else {
                continue;
            };
            charts += 1;
            let _ = write!(
                rels,
                "<Relationship Id=\"{}\" Type=\"{REL_NS}/chart\" Target=\"../charts/chart{charts}.xml\"/>",
                chart_rid(c)
            );
            out.parts.push((
                format!("xl/charts/chart{charts}.xml"),
                super::chart_out::chart_xml(chart, palette).into_bytes(),
            ));
            let _ = write!(
                out.types,
                "<Override PartName=\"/xl/charts/chart{charts}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"
            );
        }
        rels.push_str("</Relationships>");
        out.parts.push((
            format!("xl/drawings/_rels/drawing{n}.xml.rels"),
            rels.into_bytes(),
        ));
        out.parts.push((
            format!("xl/worksheets/_rels/sheet{}.xml.rels", i + 1),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL_NS}/drawing\" Target=\"../drawings/drawing{n}.xml\"/></Relationships>"
            )
            .into_bytes(),
        ));
        let _ = write!(
            out.types,
            "<Override PartName=\"/xl/drawings/drawing{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/>"
        );
    }
    let mut exts: Vec<&str> = Vec::new();
    for (i, m) in media.iter().enumerate().filter(|(i, _)| used[*i]) {
        out.parts
            .push((format!("xl/media/image{}.{}", i + 1, m.ext), m.data.clone()));
        if !exts.contains(&m.ext) {
            exts.push(m.ext);
            let _ = write!(
                out.types,
                "<Default Extension=\"{}\" ContentType=\"{}\"/>",
                m.ext, m.mime
            );
        }
    }
    out
}
