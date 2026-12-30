//! Draws what is in a field: words with their formatting, the cursor, the
//! selection and pictures.

use crate::Ink;
use crate::node::Pictures;
use crate::paint::{colour, draw_picture, draw_words, round};
use lightmail_pen::{Marker, Pen, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use vello_cpu::kurbo::{Affine, Circle, Rect as Area, Shape, Stroke};
use vello_cpu::{RenderContext, Resources};

pub struct Written {
    pub(crate) pen: Rc<RefCell<Pen>>,
    /// Stands for everything that matters for how it looks.
    pub(crate) print: u64,
    pub(crate) caret: Option<Ink>,
    pub(crate) selection: Ink,
    pub(crate) soft: Ink,
    pub(crate) marker: Ink,
    pub(crate) ring: Ink,
    pub(crate) pictures: Option<Pictures>,
    pub(crate) shift: f32,
}

impl Written {
    pub(crate) fn draw(&self, context: &mut RenderContext, resources: &mut Resources, at: (f32, f32), move_by: Affine) {
        let (x, y) = (at.0 - self.shift, at.1);
        let pen = self.pen.borrow();
        let scene = pen.scene();
        let area = |r: &Rect| {
            let (l, t) = (f64::from(x + r.x), f64::from(y + r.y));
            Area::new(l, t, l + f64::from(r.w), t + f64::from(r.h))
        };
        context.set_transform(move_by);
        let boxes = |context: &mut RenderContext, rects: &[Rect], ink: Ink, radius: f32| {
            context.set_paint(colour(ink, 1.0));
            for r in rects {
                context.fill_path(&round(area(r), &[radius; 4]).to_path(0.1));
            }
        };
        boxes(context, &scene.highlights, self.marker, 4.0);
        boxes(context, &scene.selection, self.selection, 2.0);
        boxes(context, &scene.bars, self.soft, 2.0);
        for block in &scene.blocks {
            match &block.marker {
                Some(Marker::Dot { x: dx, y: dy, radius }) => {
                    context.set_paint(colour(self.soft, 1.0));
                    let centre = (f64::from(x + dx), f64::from(y + dy));
                    context.fill_path(&Circle::new(centre, f64::from(*radius)).to_path(0.1));
                }
                Some(Marker::Number { x: dx, y: dy, layout }) => {
                    draw_words(context, resources, layout, x + dx, y + dy, move_by);
                }
                None => {}
            }
            draw_words(context, resources, block.layout, x + block.x, y + block.y, move_by);
        }
        for shown in &scene.pictures {
            let at = area(&shown.rect);
            match self.pictures.as_ref().and_then(|find| find(shown.key)) {
                Some(picture) => draw_picture(context, &picture, at, &[12.0; 4], true, 1.0),
                None => {
                    context.set_paint(colour(self.marker, 0.5));
                    context.fill_path(&round(at, &[12.0; 4]).to_path(0.1));
                }
            }
            if shown.selected {
                context.set_paint(colour(self.ring, 1.0));
                context.set_stroke(Stroke::new(3.0));
                context.stroke_path(&round(at.inset(4.0), &[15.0; 4]).to_path(0.1));
            }
        }
        for line in &scene.composing {
            context.set_paint(colour(self.soft, 1.0));
            context.fill_rect(&area(line));
        }
        if let (Some(ink), Some(caret)) = (self.caret, &scene.caret) {
            context.set_paint(colour(ink, 1.0));
            let mut at = area(caret);
            at.x0 = at.x0.round();
            at.x1 = at.x0 + f64::from(caret.w.max(2.0)).round();
            context.fill_rect(&at);
        }
    }
}
