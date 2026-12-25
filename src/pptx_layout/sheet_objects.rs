//! Pictures, shapes, text boxes and groups anchored on a worksheet (X2P-F4), drawn by the
//! slide renderer's shape walk: a spreadsheet drawing's `xdr:sp`, `xdr:pic`, `xdr:cxnSp` and
//! `xdr:grpSp` have the same DrawingML body as a slide's shapes. Each anchor is drawn into its
//! own display list, the size of its box on the grid; the shape's `a:xfrm` maps onto that box
//! (the anchor wins over the stored offset, as in Excel). A shape without an `a:xfrm` fills
//! the box.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::verifier::xml::{self, El, Node};

use super::package::Package;
use super::style::Levels;
use super::table::TableStyles;
use super::theme::{Colors, Theme};
use super::walk::{own_xfrm, Layer, Map, SlideSources, Walker};
use crate::display::{DisplayList, DisplayListBuilder};
use crate::numfmt::Locale;
use crate::opc::Parts;
use crate::text::{FontLibrary, TextError};

/// Excel's default text size in shapes and text boxes, hundredths of a point.
const SHEET_TEXT_SIZE: &str = "1100";
const EMU_PER_PT: f32 = 12_700.0;

/// Draws the objects of one workbook's drawings; parts, pictures and the theme are read once.
pub(crate) struct ObjectPainter {
    pkg: Package,
    theme: Theme,
    src: SlideSources,
    fallbacks: BTreeMap<String, u32>,
}

impl ObjectPainter {
    /// `bytes` is the workbook package; `theme_part` its theme (`xl/theme/theme1.xml`).
    pub fn new(bytes: Vec<u8>, theme_part: Option<&str>) -> Option<ObjectPainter> {
        let mut pkg = Package::new(Parts::open(bytes).ok()?);
        let theme = theme_part
            .and_then(|p| pkg.root(p))
            .map(|r| Theme::read(&r))
            .unwrap_or_default();
        let mut defaults = Levels::default();
        let list = format!(
            "<a:lstStyle xmlns:a=\"a\"><a:lvl1pPr><a:defRPr sz=\"{SHEET_TEXT_SIZE}\"/></a:lvl1pPr></a:lstStyle>"
        );
        defaults.merge_el(xml::parse(list.as_bytes()).ok().as_ref().map(|d| &d.root));
        let src = SlideSources {
            master: Rc::new(El::default()),
            layout: None,
            defaults,
            tx_styles: Default::default(),
            table_styles: Rc::new(TableStyles::read(None)),
        };
        Some(ObjectPainter {
            pkg,
            theme,
            src,
            fallbacks: BTreeMap::new(),
        })
    }

    /// Draws the object of `anchor` (an `xdr:*Anchor` of `part`) into a `width` × `height`
    /// points list; `None` when it draws nothing.
    pub fn draw(
        &mut self,
        fonts: &FontLibrary,
        part: &str,
        anchor: &El,
        width: f32,
        height: f32,
        locale: Locale,
    ) -> Result<Option<DisplayList>, TextError> {
        let Some(object) = anchor.els().find(|e| is_object(e)) else {
            return Ok(None);
        };
        let placed = placed(object, width, height);
        let (sx, sy, dx, dy) = match own_xfrm(&placed) {
            Some(x) => {
                let sx = if x.ext.0 > 0.0 {
                    width / x.ext.0 as f32
                } else {
                    1.0 / EMU_PER_PT
                };
                let sy = if x.ext.1 > 0.0 {
                    height / x.ext.1 as f32
                } else {
                    1.0 / EMU_PER_PT
                };
                (sx, sy, -(x.off.0 as f32) * sx, -(x.off.1 as f32) * sy)
            }
            None => return Ok(None),
        };
        let holder = El {
            name: "anchor".into(),
            attrs: Vec::new(),
            children: vec![Node::El(placed)],
        };
        let colors = Colors::new(&self.theme, None);
        let mut w = Walker::new(
            DisplayListBuilder::new(width, height),
            &mut self.pkg,
            fonts,
            colors,
            &self.src,
            0,
            &mut self.fallbacks,
        );
        w.regions = false;
        w.locale = locale.tag().to_string();
        w.numbers = Some(locale.numbers());
        w.part = part.to_string();
        w.children(
            &holder,
            Layer::Slide,
            Map::new(sx, sy, dx, dy),
            None,
            0,
            true,
        )?;
        let list = w.b.finish();
        Ok(Some(list).filter(|l| !l.items.is_empty()))
    }
}

/// The drawn object of an anchor (not its corners or client data).
fn is_object(e: &El) -> bool {
    matches!(
        e.local(),
        "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame" | "AlternateContent"
    )
}

/// The object with an `a:xfrm` filling the anchor box when it has none, or one of no size
/// (a writer may leave it out or write `0 × 0`, as x2t does for `.xls` drawings: the anchor
/// alone places the object). An empty transform keeps its rotation and flips.
fn placed(object: &El, width: f32, height: f32) -> El {
    let mut e = object.clone();
    if !matches!(e.local(), "sp" | "pic" | "cxnSp") {
        return e;
    }
    let empty = match own_xfrm(&e) {
        Some(x) if x.ext.0 <= 0.0 && x.ext.1 <= 0.0 => true,
        Some(_) => return e,
        None => false,
    };
    let (cx, cy) = ((width * EMU_PER_PT) as i64, (height * EMU_PER_PT) as i64);
    let Ok(x) = xml::parse(
        format!("<a:xfrm xmlns:a=\"a\"><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>").as_bytes(),
    ) else {
        return e;
    };
    let sp_pr = e.children.iter_mut().find_map(|n| match n {
        Node::El(c) if c.local() == "spPr" => Some(c),
        _ => None,
    });
    if empty {
        let old = sp_pr.and_then(|pr| {
            pr.children.iter_mut().find_map(|n| match n {
                Node::El(c) if c.local() == "xfrm" => Some(c),
                _ => None,
            })
        });
        if let Some(old) = old {
            old.children = x.root.children;
        }
        return e;
    }
    match sp_pr {
        Some(pr) => pr.children.insert(0, Node::El(x.root)),
        None => e.children.push(Node::El(El {
            name: "spPr".into(),
            attrs: Vec::new(),
            children: vec![Node::El(x.root)],
        })),
    }
    e
}
