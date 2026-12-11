//! SmartArt drawn from the drawing PowerPoint stores with it (`dsp:drawing`, usually
//! `ppt/diagrams/drawing1.xml`): the diagram's last layout as plain DrawingML shapes, in the
//! frame's coordinates. The diagram itself (data model, layout definition) is not laid out
//! again, so a diagram whose drawing is missing keeps its stand-in, and its text is shown but
//! cannot be edited.

use crate::verifier::xml::El;

use super::package::Package;
use super::stand_in::StandIn;
use super::walk::{Layer, Map, Walker, Xfrm};
use super::xform::spin;
use crate::display::Rect;
use crate::text::TextError;

/// The drawing part of the SmartArt in a frame's `a:graphicData` (`dgm:relIds`): named by the
/// data part's `dsp:dataModelExt relId` (a relationship of the slide), else the slide's only
/// `diagramDrawing` relationship.
pub(super) fn drawing_part(pkg: &mut Package, part: &str, data: Option<&El>) -> Option<String> {
    let ids = data?.child("relIds")?;
    let attr = |name: &str| {
        ids.attrs
            .iter()
            .find(|(k, _)| k.rsplit(':').next() == Some(name))
            .map(|(_, v)| v.clone())
    };
    let named = attr("dm")
        .and_then(|dm| pkg.target(part, &dm))
        .and_then(|dm| pkg.root(&dm))
        .and_then(|root| {
            root.find_all("dataModelExt")
                .into_iter()
                .find_map(|e| e.get("relId").map(str::to_string))
        })
        .and_then(|rid| pkg.target(part, &rid));
    named.or_else(|| {
        let rels = pkg.rels(part);
        let mut it = rels
            .iter()
            .filter(|r| r.kind == "diagramDrawing" && !r.external);
        match (it.next(), it.next()) {
            (Some(only), None) => Some(only.target.clone()),
            _ => None,
        }
    })
}

/// Whether an `mc:AlternateContent` choice holds a SmartArt frame whose stored drawing has
/// shapes, so the drawing is preferred over the fallback picture.
pub(super) fn choice_has_drawing(pkg: &mut Package, part: &str, choice: &El) -> bool {
    choice.els().any(|e| {
        let data = e.child("graphic").and_then(|g| g.child("graphicData"));
        e.local() == "graphicFrame"
            && data.and_then(|d| d.get("uri")).map(StandIn::of_uri) == Some(StandIn::SmartArt)
            && drawing_part(pkg, part, data)
                .and_then(|d| pkg.root(&d))
                .is_some_and(|root| root.child("spTree").is_some_and(|t| t.els().count() > 2))
    })
}

impl Walker<'_, '_> {
    /// Draws the SmartArt of a frame at `r` from its stored drawing; false when there is
    /// none (the caller then draws the stand-in). Its text is collected for find and copy,
    /// never as an edit target.
    pub(super) fn smartart(
        &mut self,
        data: Option<&El>,
        x: &Xfrm,
        r: Rect,
    ) -> Result<bool, TextError> {
        let part = self.part.clone();
        let Some(drawing) = drawing_part(self.pkg, &part, data) else {
            return Ok(false);
        };
        let Some(root) = self.pkg.root(&drawing) else {
            return Ok(false);
        };
        let Some(tree) = root.child("spTree") else {
            return Ok(false);
        };
        let before = self.b.items().len();
        // The drawing's shapes are in EMU from the frame's top-left corner.
        let sx = if x.ext.0 > 0.0 {
            r.w / x.ext.0 as f32
        } else {
            0.0
        };
        let sy = if x.ext.1 > 0.0 {
            r.h / x.ext.1 as f32
        } else {
            0.0
        };
        let map = Map::new(sx, sy, r.x, r.y);
        let editable = std::mem::replace(&mut self.slide_layer, false);
        self.part = drawing;
        self.push_tf(spin(r, x.rot, false, false));
        let res = self.children(tree, Layer::Slide, map, None, 1, false);
        self.pop_tf();
        self.part = part;
        self.slide_layer = editable;
        res?;
        Ok(self.b.items().len() > before)
    }
}
