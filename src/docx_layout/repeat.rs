//! What drawing the content of a page's header, footer or heading rows costs
//! ([`crate::display::repeats`]).

use super::drawing::{Float, FloatContent, Geom};
use super::images::Images;
use super::read::{Block, Inline};
use super::table::{MRow, MTable};
use crate::display::repeats::{self, OBJECT};

fn picture(images: &Images, part: &str) -> u64 {
    repeats::picture(images.get(part).map_or(0, |(_, d)| d.len()))
}

fn geom(g: &Geom) -> u64 {
    match g {
        Geom::Path(p) => p.cmds.len() as u64,
        _ => 0,
    }
}

fn float(f: &Float, images: &Images) -> u64 {
    let content = match &f.content {
        FloatContent::Picture(part) => picture(images, part),
        FloatContent::TextBox(blocks, _) => cost(blocks, images),
        FloatContent::Shape => 0,
        FloatContent::Group(parts) => parts
            .iter()
            .map(|p| {
                OBJECT
                    + geom(&p.geom)
                    + p.picture.as_ref().map_or(0, |x| picture(images, x))
                    + p.text.as_ref().map_or(0, |t| cost(&t.0, images))
            })
            .sum(),
        FloatContent::WordArt(w) => w.text.len() as u64,
    };
    OBJECT + geom(&f.geom) + content
}

/// What drawing `blocks` once costs, in characters.
pub(super) fn cost(blocks: &[Block], images: &Images) -> u64 {
    let block = |b: &Block| match b {
        Block::Para(p) => {
            let inline = |i: &Inline| match i {
                Inline::Text(t, _) => t.len() as u64,
                Inline::Image { part, .. } => picture(images, part),
                Inline::Float(f) => float(f, images),
                _ => 1,
            };
            OBJECT + p.inlines.iter().map(inline).sum::<u64>()
        }
        Block::Table(t) => {
            let cells = t.rows.iter().flat_map(|r| &r.cells);
            cells.map(|c| OBJECT + cost(&c.blocks, images)).sum()
        }
    };
    blocks.iter().map(block).sum()
}

/// What drawing measured rows once costs, in characters.
pub(super) fn rows_cost(rows: &[MRow], images: &Images) -> u64 {
    let table = |t: &MTable| rows_cost(&t.rows, images);
    rows.iter()
        .flat_map(|r| &r.cells)
        .map(|c| {
            let text = |p: &super::measure::MPara| {
                let pieces = p.laid.iter().map(|l| l.text.len() as u64);
                let shown = p.lines.iter().flat_map(|l| &l.objects);
                let pictures = shown.map(|o| picture(images, &o.0)).sum::<u64>();
                OBJECT + pieces.sum::<u64>() + pictures
            };
            OBJECT
                + c.paras.iter().map(text).sum::<u64>()
                + c.tables.iter().map(table).sum::<u64>()
                + c.floats
                    .iter()
                    .map(|f| float(f.object(), images))
                    .sum::<u64>()
        })
        .sum()
}
