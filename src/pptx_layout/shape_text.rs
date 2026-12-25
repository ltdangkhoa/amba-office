//! A shape's text body: list styles and body properties inherited from its placeholders,
//! laid out in the shape's text rectangle (or, for SmartArt drawing shapes, their own
//! `dsp:txXfrm`), turned with the shape but never mirrored.

use std::rc::Rc;

use crate::verifier::xml::El;

use super::style::BodyProps;
use super::text::TextCtx;
use super::theme::Colors;
use super::walk::{ph_class, read_xfrm, Map, Walker, Xfrm};
use super::xform::spin;
use crate::display::Rect;
use crate::pptx::shapes::{placeholder, shape_id};
use crate::text::TextError;

impl Walker<'_, '_> {
    /// Lays out and paints the text body `tx` of shape `e` (at `x`, mapped by `map`) into
    /// `text_box`, its geometry's text rectangle. A SmartArt drawing shape's `dsp:txXfrm`
    /// gives its text a rectangle (and rotation) of its own instead.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn shape_text(
        &mut self,
        e: &El,
        tx: &El,
        inh: &(Option<Rc<El>>, Option<Rc<El>>),
        style: Option<&El>,
        x: &Xfrm,
        map: Map,
        text_box: Rect,
        colors: &Colors<'_>,
    ) -> Result<(), TextError> {
        let ty = placeholder(e).map(|p| p.0);
        let mut levels = self.src.defaults.clone();
        if let Some(t) = &ty {
            let i = match ph_class(t) {
                "title" => 0,
                "body" => 1,
                _ => 2,
            };
            levels.merge(&self.src.tx_styles[i]);
        }
        for inherited in [inh.1.as_deref(), inh.0.as_deref()].into_iter().flatten() {
            levels.merge_el(inherited.child("txBody").and_then(|t| t.child("lstStyle")));
        }
        if let Some(c) = style
            .and_then(|s| s.child("fontRef"))
            .and_then(|f| f.els().next())
        {
            for l in levels.0.iter_mut() {
                l.def_run.color = Some(c.clone());
            }
        }
        levels.merge_el(tx.child("lstStyle"));
        let mut body = BodyProps::default();
        for src in [inh.1.as_deref(), inh.0.as_deref(), Some(e)]
            .into_iter()
            .flatten()
        {
            if let Some(bp) = src.child("txBody").and_then(|t| t.child("bodyPr")) {
                body.merge(&BodyProps::read(bp));
            }
        }
        let (rect, pivot, turn) = match e.child("txXfrm").and_then(read_xfrm) {
            Some(t) => {
                let tr = map.rect(t.off.0, t.off.1, t.ext.0, t.ext.1);
                (tr, tr, t.rot)
            }
            None => {
                let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
                (text_box, r, x.rot + if x.flip_v { 180.0 } else { 0.0 })
            }
        };
        self.push_tf(spin(pivot, turn, false, false));
        let ctx = TextCtx {
            fonts: self.fonts,
            colors,
            slide_number: self.index + 1,
            lines: self.lines.is_some(),
        };
        let laid = ctx.paint(&mut self.b, tx, &levels, &body, rect)?;
        let at = shape_id(e)
            .filter(|_| self.slide_layer && e.local() == "sp" && !self.top_id.is_empty())
            .map(|id| (id, None));
        self.collect(&laid, at, None);
        self.pop_tf();
        Ok(())
    }
}
